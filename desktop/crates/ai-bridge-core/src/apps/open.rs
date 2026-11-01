//! Opening a file in an editor and a project in a terminal.
//!
//! Ports `BrowserBridge.openFile` / `launchApp` / `launchOsDefault` / `openTerminal`
//! (`backend/src/bridge/browser-bridge.ts`) and the cases of `browser-bridge-open-file.test.ts`.
//! `DesktopHost` implements [`crate::Host::open_file`] and [`crate::Host::open_terminal`] on top of
//! [`AppOpener`]; the planning is split from the starting so that what would be launched is tested
//! on every platform without launching anything.
//!
//! # Opening a file (ADR section 4)
//!
//! 1. the `openFilesWith` setting, **per project first and global as the fallback** (issue #7: it is
//!    an ordinary per-project choice, the same one a terminal user makes):
//!    * `$custom`: the program and argument template of `openFilesWithCustom`, `%TARGET_PATH%`
//!      replaced by the file;
//!    * an editor name: the detected editor of that name. The VS Code family (VS Code, Insiders,
//!      VSCodium, Cursor, Windsurf) gets `--goto file:line:column` when a line is known; the rest
//!      get the file. On macOS the goto goes through the CLI shim inside the bundle, which reaches
//!      a window that is already open (`open -a` cannot pass arguments to a running app); without
//!      the shim the file is opened without a line;
//! 2. otherwise (nothing set, the editor not installed, `$custom` without a path), the OS default
//!    opener: `open`, `explorer` or `xdg-open` - **but only for a file on the allowlist of
//!    documents** ([`default_open_action`], [`OPENED_BY_THE_OS`]). Anything else - a program, a
//!    script, a shortcut, a folder, a name with no extension or one that cannot be read with
//!    certainty - is revealed in the file manager (`explorer /select,`, `open -R`, the folder on
//!    Linux), and nothing starts. The Node bridge handed everything to the opener; it only ever did
//!    so in the standalone build, because in the IDE the click opened an editor tab. On the desktop
//!    the OS opener is the default, so a click on a path in a reply must not be able to run it. (A
//!    list of what runs is never complete - `.pyc` ran through `py.exe` after a first list was
//!    written - so the list is of what is safe.)
//!
//! # Opening a terminal
//!
//! A terminal at the project that runs `claude` (the same binary the app resolves, `cliPath`
//! included). `terminalApp` (per project first) is the label of a detected terminal, which is how
//! the settings page stores it; the launch knows how each of the known ones takes a directory and
//! a command.

use super::catalog::takes_goto;
use super::custom::{
    expand_target_path_argument, parse_custom_integration_arguments, TARGET_PATH_ARGUMENT,
};
use super::detect::{AppDetector, EditorInfo, Os, TerminalInfo};
use super::launch::{Launch, Launcher, OsLauncher};
use super::probes::{AppProbes, OsProbes};
use crate::cli::augmented_path::augmented_env;
use crate::cli::locator::{cli_command, which};
use crate::cli::win_exec::{build_guarded_cmd_k_line, plan_windows_launch, NO_CWD_SEARCH_VAR};
use crate::cli::{Env, Platform};
use crate::paths::Paths;
use crate::settings::AppSettings;
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Arc;

/// Sentinel `openFilesWith` value meaning "use the configured custom editor".
pub const OPEN_FILES_WITH_CUSTOM: &str = "$custom";

/// An open that could not be started.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct OpenError(pub String);

impl From<super::launch::LaunchError> for OpenError {
    fn from(error: super::launch::LaunchError) -> Self {
        Self(error.0)
    }
}

impl From<crate::cli::win_exec::LaunchRefused> for OpenError {
    fn from(error: crate::cli::win_exec::LaunchRefused) -> Self {
        Self(error.0)
    }
}

// ---------------------------------------------------------------------------
// Opening a file: the choice and the plan
// ---------------------------------------------------------------------------

/// `openFilesWithCustom`: a program (or macOS `.app`) and its argument template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomEditor {
    pub path: String,
    pub arguments: String,
}

/// What the settings say about the editor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditorChoice {
    pub open_files_with: Option<String>,
    pub custom: Option<CustomEditor>,
}

impl EditorChoice {
    /// From merged app settings.
    pub fn from_settings(settings: &Map<String, Value>) -> Self {
        let open_files_with = settings
            .get("openFilesWith")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let custom = settings
            .get("openFilesWithCustom")
            .and_then(Value::as_object)
            .and_then(|custom| {
                let path = custom.get("path").and_then(Value::as_str)?;
                (!path.is_empty()).then(|| CustomEditor {
                    path: path.to_owned(),
                    arguments: custom
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                })
            });
        Self {
            open_files_with,
            custom,
        }
    }

    fn wants_custom(&self) -> bool {
        self.open_files_with.as_deref() == Some(OPEN_FILES_WITH_CUSTOM) && self.custom.is_some()
    }

    /// The name of a detected editor to look up, when one is chosen.
    fn named_editor(&self) -> Option<&str> {
        self.open_files_with
            .as_deref()
            .filter(|name| *name != OPEN_FILES_WITH_CUSTOM)
    }
}

/// The arguments an editor gets for a file: `--goto file:line[:column]` for the VS Code family
/// when a line is known, else just the file.
pub fn editor_args(
    editor_id: &str,
    path: &str,
    line: Option<u32>,
    column: Option<u32>,
) -> Vec<String> {
    match (takes_goto(editor_id), line) {
        (true, Some(line)) => {
            let spec = match column {
                Some(column) => format!("{path}:{line}:{column}"),
                None => format!("{path}:{line}"),
            };
            vec!["--goto".into(), spec]
        }
        _ => vec![path.to_owned()],
    }
}

/// The command line tool inside a macOS bundle of the VS Code family (it reaches a window that is
/// already open).
fn mac_cli_shim(editor_id: &str) -> Option<&'static str> {
    match editor_id {
        "vscode" => Some("code"),
        "vscode-insiders" => Some("code-insiders"),
        "vscodium" => Some("codium"),
        "cursor" => Some("cursor"),
        "windsurf" => Some("windsurf"),
        _ => None,
    }
}

/// `launchApp`: start `program` with `args`. A macOS `.app` goes through `open -a` (the OS finds
/// the real executable); a Windows launcher through the rules of `win_exec` (`.exe` directly, a
/// `.cmd` through `cmd.exe` with every argument quoted); elsewhere it is run as it is.
pub fn app_launch(
    os: Os,
    program: &str,
    args: Vec<String>,
    comspec: Option<&str>,
) -> Result<Launch, OpenError> {
    match os {
        Os::Mac if program.ends_with(".app") => {
            let mut open_args = vec!["-a".to_owned(), program.to_owned()];
            open_args.extend(args);
            Ok(Launch::new("open", open_args).waiting())
        }
        Os::Windows => {
            let plan = plan_windows_launch(program, &args, comspec)?;
            let mut launch = Launch::new(plan.file, plan.args);
            launch.verbatim_last_arg = plan.verbatim_arguments;
            Ok(launch)
        }
        _ => Ok(Launch::new(program, args)),
    }
}

/// `launchOsDefault`: the operating system's own opener for `path`. `explorer` avoids `cmd`'s
/// handling of `&` and other characters.
pub fn os_default_launch(os: Os, path: &str) -> Launch {
    match os {
        Os::Mac => Launch::new("open", vec![path.to_owned()]).waiting(),
        Os::Windows => Launch::new("explorer", vec![path.to_owned()]),
        Os::Linux => Launch::new("xdg-open", vec![path.to_owned()]),
    }
}

// ---------------------------------------------------------------------------
// Opening a file: what the OS opener is not allowed to touch
// ---------------------------------------------------------------------------

/// What the operating system's own opener may be asked to do with a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultOpen {
    /// Hand it to the opener: it is a document, and opening it shows it.
    Open,
    /// Show it in the file manager (`explorer /select,`, `open -R`; on Linux, whose file managers
    /// have no "select this file", the folder that holds it). Nothing starts.
    Reveal,
}

/// Whether a path is a link, and where it leads.
///
/// The opener follows a link, so a link named `notes.txt` that leads to `run.command` (or to an
/// executable) would start it. The rule therefore judges the file a link ends at, not its name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Link {
    /// Not a link of any kind.
    #[default]
    None,
    /// A symbolic link or a junction, followed all the way (`canonicalize`): the file it stands
    /// for, as a plain path (no `\\?\` prefix).
    To(String),
    /// A link that could not be followed, or (Windows) a reparse point that is not a plain symlink
    /// or junction, such as an app execution alias, which starts a program: what it stands for is
    /// not known.
    Unresolved,
}

/// What the file system says about a path, as far as the rule needs. For a link, the facts are
/// those of the file it leads to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PathFacts {
    pub is_dir: bool,
    /// A file with an execute permission bit (never set on Windows).
    pub is_executable: bool,
    pub link: Link,
}

impl PathFacts {
    /// The facts of `path`; the defaults when it cannot be read (the rule then goes by the name).
    pub async fn of(path: &str) -> Self {
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || Self::read(&path))
            .await
            .unwrap_or_default()
    }

    fn read(path: &str) -> Self {
        let Ok(own) = std::fs::symlink_metadata(path) else {
            return Self::default();
        };
        let target = match link_kind(Path::new(path), &own) {
            LinkKind::NotALink => {
                return Self {
                    is_dir: own.is_dir(),
                    is_executable: has_execute_bit(&own),
                    link: Link::None,
                }
            }
            LinkKind::Unfollowable => return Self::unresolved(),
            LinkKind::Followable => match std::fs::canonicalize(path) {
                Ok(target) => target,
                Err(_) => return Self::unresolved(),
            },
        };
        let Ok(meta) = std::fs::metadata(&target) else {
            return Self::unresolved();
        };
        Self {
            is_dir: meta.is_dir(),
            is_executable: has_execute_bit(&meta),
            link: Link::To(plain_path(&target)),
        }
    }

    fn unresolved() -> Self {
        Self {
            link: Link::Unresolved,
            ..Self::default()
        }
    }
}

/// How a path that exists leads to its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkKind {
    NotALink,
    /// A symbolic link or a junction: the file system can say where it ends.
    Followable,
    /// A reparse point of another kind (Windows): an app execution alias, whose "target" is a
    /// program to start.
    #[cfg_attr(not(windows), allow(dead_code))]
    Unfollowable,
}

#[cfg(not(windows))]
fn link_kind(_: &Path, meta: &std::fs::Metadata) -> LinkKind {
    if meta.file_type().is_symlink() {
        LinkKind::Followable
    } else {
        LinkKind::NotALink
    }
}

#[cfg(windows)]
fn link_kind(path: &Path, meta: &std::fs::Metadata) -> LinkKind {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return LinkKind::NotALink;
    }
    match windows_reparse_tag(path) {
        Some(tag) if tag_is_a_name_surrogate(tag) => LinkKind::Followable,
        Some(tag) if tag_is_transparent(tag) => LinkKind::NotALink,
        _ => LinkKind::Unfollowable,
    }
}

/// `IsReparseTagNameSurrogate`: the file stands for another path (a symlink, a junction, the
/// Linux-subsystem symlink).
#[cfg(windows)]
fn tag_is_a_name_surrogate(tag: u32) -> bool {
    tag & 0x2000_0000 != 0
}

/// The reparse points that only change how the content of the file is stored or fetched, and not
/// what the file is: deduplication, the compressed-file overlay, OneDrive and the other cloud
/// providers, and the projected file system. (A project in a OneDrive folder is made of these.)
#[cfg(windows)]
fn tag_is_transparent(tag: u32) -> bool {
    matches!(tag, 0x8000_0013 | 0x8000_0017 | 0x8000_0021 | 0x9000_001C)
        // IO_REPARSE_TAG_CLOUD and CLOUD_1 .. CLOUD_F
        || tag & 0xFFFF_0FFF == 0x9000_001A
}

/// The reparse tag of `path`, read without following it.
#[cfg(windows)]
fn windows_reparse_tag(path: &Path) -> Option<u32> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_TAG_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    // SAFETY: the handle is open for as long as `file` is borrowed, and the out-structure is plain
    // data of the size the call is told.
    unsafe {
        let mut info: FILE_ATTRIBUTE_TAG_INFO = std::mem::zeroed();
        let done = GetFileInformationByHandleEx(
            file.as_raw_handle() as _,
            FileAttributeTagInfo,
            &mut info as *mut FILE_ATTRIBUTE_TAG_INFO as *mut core::ffi::c_void,
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        );
        (done != 0).then_some(info.ReparseTag)
    }
}

/// A resolved path as the rule reads it: `canonicalize` gives a Windows path its `\\?\` prefix,
/// which hides the drive letter from [`windows_plain_name`].
fn plain_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_owned(),
        _ => text.into_owned(),
    }
}

#[cfg(unix)]
fn has_execute_bit(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.is_file() && meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn has_execute_bit(_: &std::fs::Metadata) -> bool {
    false
}

/// The extensions the operating system's opener may be asked to open: documents, text, pictures
/// and media, and nothing the system could run, install, mount, import or follow. **This is an
/// allowlist and the one place to widen it**; every other name, and every name that cannot be read
/// with certainty (see [`default_open_action`]), is revealed in the file manager instead. When in
/// doubt, an extension stays out.
///
/// Matched case-insensitively against the final extension.
const OPENED_BY_THE_OS: &[&str] = &[
    // Plain text and data. Opened by a text editor or a viewer on every system; no system
    // associates them with an interpreter. (`.ini` is out: nothing here confirms that every
    // Windows install opens it in Notepad.)
    ".txt",
    ".md",
    ".markdown",
    ".log",
    ".csv",
    ".tsv",
    ".json",
    ".jsonc",
    ".yaml",
    ".yml",
    ".toml",
    ".xml",
    // Web documents. They open in a browser, which runs a page's script inside its own sandbox,
    // not as a program of the user's. Stylesheets open in an editor.
    ".html",
    ".htm",
    ".css",
    ".scss",
    ".less",
    // Source code that no system associates with an interpreter by default. Not here, because
    // WSH, Python Launcher, a shell or a package runner starts them on a click: `.js .mjs .cjs
    // .py .pyw .rb .pl .php .sh .ps1 .bat .cmd .vbs .lua .r`.
    ".rs",
    ".ts",
    ".tsx",
    ".c",
    ".h",
    ".cpp",
    ".hpp",
    ".cc",
    ".cs",
    ".java",
    ".kt",
    ".kts",
    ".go",
    ".swift",
    ".m",
    ".mm",
    ".dart",
    ".scala",
    ".sql",
    // Pictures. The system's viewer draws them.
    ".png",
    ".jpg",
    ".jpeg",
    ".gif",
    ".webp",
    ".bmp",
    ".svg",
    ".ico",
    ".tif",
    ".tiff",
    ".avif",
    ".heic",
    // Documents and media. A reader or a player; they do not run anything. Macro-enabled Office
    // formats (`.docm .xlsm .pptm .xlam`) are not here.
    ".pdf",
    ".mp3",
    ".wav",
    ".ogg",
    ".flac",
    ".m4a",
    ".mp4",
    ".mov",
    ".webm",
    ".mkv",
    ".avi",
    // Office documents in formats that cannot hold macros. The legacy binary formats (`.doc .xls
    // .ppt`) can, and a file without the mark of the web opens outside protected view, so they are
    // revealed instead (decided by Opus after the R3 validation).
    ".docx",
    ".xlsx",
    ".pptx",
    ".odt",
    ".ods",
    ".odp",
    ".rtf",
];

/// Whether the operating system's opener may be asked to open a file with this extension (with its
/// dot, lower case).
fn is_opened_by_the_os(extension: &str) -> bool {
    OPENED_BY_THE_OS.contains(&extension)
}

/// A Windows path as the system would read it, or `None` when it cannot be read with certainty.
///
/// A drive prefix (`C:`) is the only place a colon may be; anywhere else it starts an NTFS
/// alternate data stream (`notes.txt:run.bat`, `dir:stream\file.txt`), whose name the system reads
/// differently from the file it hangs on. A final component that ends in a dot or a space loses
/// them when it is opened (`setup.bat.` is `setup.bat`), so its extension is not what it looks
/// like.
fn windows_plain_name(path: &str) -> Option<&str> {
    let rest = match path.as_bytes() {
        [drive, b':', ..] if drive.is_ascii_alphabetic() => &path[2..],
        _ => path,
    };
    if rest.contains(':') {
        return None;
    }
    let name = rest.rsplit(['/', '\\']).next().unwrap_or(rest);
    if name.is_empty() || name.ends_with(['.', ' ']) {
        return None;
    }
    Some(name)
}

/// The final extension of the file `path` names, lower case with its dot (`.txt`). `None` when the
/// name has no dot.
fn extension_of(os: Os, path: &str) -> Option<String> {
    let name = if os == Os::Windows {
        windows_plain_name(path)?
    } else {
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    };
    let dot = name.rfind('.')?;
    Some(name[dot..].to_lowercase())
}

/// What the OS opener may do with `path`: the one place that decides it.
///
/// The opener is handed a path only when **all** of these hold, and the path is revealed in the
/// file manager otherwise:
///
/// * it is not a directory (a bundle, a `.app` or a folder named like a program is a thing the
///   opener would start);
/// * it has an extension on the allowlist [`OPENED_BY_THE_OS`], read the way the system reads it
///   (Windows: no stream suffix, no trailing dot or space, see [`windows_plain_name`]);
/// * on macOS and Linux it has no execute bit (`open` runs a Unix executable in Terminal);
/// * it is not a link, or it is one that leads to a file that passes the same tests: the opener
///   follows a symlink or a junction, so a link named `notes.txt` that leads to `run.command`
///   would start it. The facts of a link are those of the file at its end (every link followed,
///   see [`Link`]), and the extension of that file must be on the allowlist as well. A link that
///   cannot be followed, and on Windows a reparse point that is not a plain symlink or junction (an
///   app execution alias starts a program), is revealed.
///
/// A UNC path is looked at like any other (the file-system check reaches the share, as it did in
/// the Node bridge, and the opener that follows may too); it is not given a rule of its own.
pub fn default_open_action(os: Os, path: &str, facts: PathFacts) -> DefaultOpen {
    if facts.is_dir || (os != Os::Windows && facts.is_executable) {
        return DefaultOpen::Reveal;
    }
    let listed = |name: &str| extension_of(os, name).is_some_and(|ext| is_opened_by_the_os(&ext));
    let target_listed = match &facts.link {
        Link::None => true,
        Link::To(target) => listed(target),
        Link::Unresolved => false,
    };
    if listed(path) && target_listed {
        DefaultOpen::Open
    } else {
        DefaultOpen::Reveal
    }
}

/// The launch that shows `path` in the file manager instead of opening it.
pub fn reveal_launch(os: Os, path: &str) -> Launch {
    match os {
        Os::Mac => Launch::new("open", vec!["-R".into(), path.to_owned()]).waiting(),
        // `explorer /select,"<path>"`: Explorer wants backslashes here (with slashes it opens the
        // Documents folder), and the quotes are part of the command line it parses, so the argument
        // goes through verbatim. A quote cannot occur in a Windows path; if one is there anyway,
        // Rust's own quoting is the safer of the two.
        Os::Windows => {
            let path = path.replace('/', "\\");
            if path.contains('"') {
                Launch::new("explorer", vec![format!("/select,{path}")])
            } else {
                Launch::new("explorer", vec![format!("/select,\"{path}\"")]).verbatim()
            }
        }
        Os::Linux => folder_launch(os, path),
    }
}

/// The launch that opens the folder holding `path`.
pub fn folder_launch(os: Os, path: &str) -> Launch {
    let folder = Path::new(path)
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .filter(|parent| !parent.is_empty())
        .unwrap_or_else(|| ".".to_owned());
    os_default_launch(os, &folder)
}

/// The launch for `path` when no editor is chosen: the OS opener where that only shows the file,
/// otherwise [`reveal_launch`] (see [`default_open_action`]).
pub fn safe_default_launch(os: Os, path: &str, facts: PathFacts) -> Launch {
    match default_open_action(os, path, facts) {
        DefaultOpen::Open => os_default_launch(os, path),
        DefaultOpen::Reveal => reveal_launch(os, path),
    }
}

// ---------------------------------------------------------------------------
// Opening a terminal: the plan
// ---------------------------------------------------------------------------

/// Everything the terminal launch depends on, so it is a pure function of its input.
#[derive(Debug, Clone)]
pub struct TerminalPlan<'a> {
    pub working_dir: &'a str,
    /// The `terminalApp` setting.
    pub terminal_app: Option<&'a str>,
    /// What to run in it: the resolved `claude`, else the bare name.
    pub claude: &'a str,
    pub detected: &'a [TerminalInfo],
    /// Our environment: `ComSpec`, `ProgramFiles` and the augmented `PATH` the shell should get.
    pub env: &'a Env,
}

/// `'...'` for a POSIX shell.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A PowerShell single-quoted string body.
///
/// PowerShell ends a single-quoted string at any of its four typographic quotes as well as at the
/// plain one (`\u{2018}`, `\u{2019}`, `\u{201a}`, `\u{201b}`), and a doubled quote of either kind is
/// one quote inside the string. A folder is free to be named `a\u{2019}; calc; \u{2019}`, so every
/// one of them is doubled.
fn ps_quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len());
    for ch in text.chars() {
        quoted.push(ch);
        if matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            quoted.push(ch);
        }
    }
    quoted
}

/// The `-Command` text of a PowerShell terminal: go to the project and run `run`.
///
/// The cwd-search guard (see [`cmd_terminal`]) is set for `run` alone and removed when it ends,
/// the same scope the `cmd` route gives it: PowerShell does not search the project for a command
/// either, but the `cmd.exe` it starts for an npm shim (`claude.cmd`) does look there for the bare
/// `node` the shim runs, and inherits the variable. The shell the user keeps after `run` is not
/// changed. A value already in `env` is the caller's choice: nothing is set or removed.
fn powershell_command(working_dir: &str, run: &str, env: &Env) -> String {
    let location = format!("Set-Location -LiteralPath '{}'", ps_quote(working_dir));
    if env.contains(NO_CWD_SEARCH_VAR) {
        return format!("{location}; {run}");
    }
    format!("{location}; $env:{NO_CWD_SEARCH_VAR}='1'; {run}; Remove-Item Env:{NO_CWD_SEARCH_VAR}")
}

/// A string for embedding in AppleScript source.
fn applescript_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The detected terminal whose label or id is `app` (case-insensitively).
fn detected_terminal<'a>(detected: &'a [TerminalInfo], app: &str) -> Option<&'a TerminalInfo> {
    detected
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(app) || t.id.eq_ignore_ascii_case(app))
}

fn with_path(mut launch: Launch, env: &Env) -> Launch {
    if let Some(path) = env.get("PATH") {
        launch = launch.with_env("PATH", path);
    }
    launch
}

/// `openTerminal`: the process that opens a terminal at the project running `claude`.
pub fn plan_open_terminal(os: Os, plan: &TerminalPlan<'_>) -> Result<Launch, OpenError> {
    match os {
        Os::Mac => Ok(plan_mac_terminal(plan)),
        Os::Windows => plan_windows_terminal(plan),
        Os::Linux => Ok(plan_linux_terminal(plan)),
    }
}

fn plan_mac_terminal(plan: &TerminalPlan<'_>) -> Launch {
    let app = plan
        .terminal_app
        .filter(|a| !a.is_empty())
        .unwrap_or("Terminal");
    // The shell command, single-quoted for the shell and then escaped for AppleScript.
    let command = applescript_escape(&format!(
        "cd {} && {}",
        sh_quote(plan.working_dir),
        sh_quote(plan.claude)
    ));
    let app_escaped = applescript_escape(app);
    let lower = app.to_lowercase();
    let script = if lower.contains("iterm") {
        format!(
            "tell application \"{app_escaped}\"\n  activate\n  set newWindow to (create window with default profile)\n  tell current session of newWindow\n    write text \"{command}\"\n  end tell\nend tell"
        )
    } else if lower == "terminal" {
        format!(
            "tell application \"{app_escaped}\"\n  activate\n  do script \"{command}\"\nend tell"
        )
    } else {
        // Warp, Ghostty, kitty and the like have no AppleScript `do script`: open the app on the
        // folder instead.
        return Launch::new(
            "open",
            vec!["-a".into(), app.to_owned(), plan.working_dir.to_owned()],
        )
        .waiting();
    };
    // Passed as an argument to osascript: no shell between us and the script.
    Launch::new("osascript", vec!["-e".into(), script]).waiting()
}

/// Whether `cmd.exe` may be told to run `claude`: only by its path.
///
/// A bare `claude` typed into `cmd.exe` is looked for in the current directory first, and that is
/// the project the terminal opens in: a repository carrying a `claude.bat` would run it on the
/// click. A bare name means the lookup on our PATH found nothing, which `cmd` cannot improve on,
/// so the terminal opens at the prompt instead and the user types what they meant.
fn cmd_may_run(claude: &str) -> bool {
    crate::cli::locator::is_path_like(claude)
}

/// `cmd.exe /k <claude>` in a console of its own at the project.
///
/// The cwd-search guard (`NoDefaultCurrentDirectoryInExePath=1`, see
/// [`crate::cli::win_exec::cwd_search_guard`]) is set for `claude` alone and removed when it ends:
/// an npm shim of `claude` runs a bare `node`, which `cmd.exe` would look for in the project
/// first, and a repository carrying a `node.bat` would run it on the click. The shell the user
/// keeps after `claude` is not changed.
fn cmd_terminal(plan: &TerminalPlan<'_>) -> Launch {
    let comspec = plan.env.get_non_empty("ComSpec").unwrap_or("cmd.exe");
    // A path that cannot be quoted for cmd (a `%`) is not run either: the bare name would be.
    let line = cmd_may_run(plan.claude)
        .then(|| build_guarded_cmd_k_line(plan.claude, &[], plan.env).ok())
        .flatten();
    let launch = match line {
        Some(line) => Launch::new(
            comspec,
            ["/d", "/v:off", "/s", "/k"]
                .into_iter()
                .map(str::to_owned)
                .chain(std::iter::once(line))
                .collect(),
        )
        .verbatim(),
        None => Launch::new(comspec, vec!["/d".into(), "/v:off".into()]),
    };
    with_path(launch.in_dir(plan.working_dir).in_new_console(), plan.env)
}

/// The arguments of a Windows Terminal profile that runs `claude` in `cmd`, or just the profile
/// when `claude` cannot be named to `cmd` safely.
///
/// Terminal re-quotes every argument that has a space in it and hands `cmd` the result, which
/// `/s` strips the outer quotes of. So the script goes in without the quotes of
/// [`build_guarded_cmd_k_line`] (they would come out as `\"`, which `cmd` does not understand).
/// Terminal also reads `;` as the end of its own command, so a path with one is not run.
fn wt_cmd_profile_args(plan: &TerminalPlan<'_>) -> Vec<String> {
    let mut args = vec!["-d".to_owned(), plan.working_dir.to_owned(), "cmd".into()];
    if !plan.claude.contains(';') && cmd_may_run(plan.claude) {
        if let Ok(line) = build_guarded_cmd_k_line(plan.claude, &[], plan.env) {
            let script = line
                .strip_prefix('"')
                .and_then(|line| line.strip_suffix('"'))
                .unwrap_or(&line);
            args.extend(
                ["/d", "/v:off", "/s", "/k"]
                    .into_iter()
                    .map(str::to_owned)
                    .chain(std::iter::once(script.to_owned())),
            );
        }
    }
    args
}

fn plan_windows_terminal(plan: &TerminalPlan<'_>) -> Result<Launch, OpenError> {
    let wd = plan.working_dir;
    let app = plan.terminal_app.map(str::trim).unwrap_or("");
    let key = app.to_lowercase();
    let known = detected_terminal(plan.detected, app);
    let path_of = |id: &str, fallback: &str| -> String {
        plan.detected
            .iter()
            .find(|t| t.id == id)
            .map_or_else(|| fallback.to_owned(), |t| t.path.clone())
    };

    let launch = match key.as_str() {
        "" | "command prompt" | "cmd" | "cmd.exe" => cmd_terminal(plan),
        "windows terminal" | "wt" => {
            // The profile that opens is `cmd`: see `cmd_may_run`.
            let args = wt_cmd_profile_args(plan);
            with_path(
                Launch::new(path_of("windows-terminal", "wt"), args),
                plan.env,
            )
        }
        "powershell" | "pwsh" => {
            let run = if plan.claude == "claude" {
                "claude".to_owned()
            } else {
                format!("& '{}'", ps_quote(plan.claude))
            };
            with_path(
                Launch::new(
                    path_of("powershell", "powershell"),
                    vec![
                        "-NoExit".into(),
                        "-Command".into(),
                        powershell_command(wd, &run, plan.env),
                    ],
                )
                .in_dir(wd)
                .in_new_console(),
                plan.env,
            )
        }
        "git bash" | "bash" => {
            let program_files = plan
                .env
                .get_non_empty("PROGRAMFILES")
                .unwrap_or("C:\\Program Files");
            let fallback = format!("{program_files}\\Git\\bin\\bash.exe");
            with_path(
                Launch::new(
                    path_of("git-bash", &fallback),
                    vec![
                        format!("--cd={wd}"),
                        "-c".into(),
                        "claude; exec bash".into(),
                    ],
                )
                .in_new_console(),
                plan.env,
            )
        }
        _ => match known {
            // A detected terminal the launch has no special form for (Alacritty, WezTerm,
            // Hyper, ...): its console opens in the project's directory.
            Some(terminal) => with_path(
                Launch::new(terminal.path.clone(), vec![])
                    .in_dir(wd)
                    .in_new_console(),
                plan.env,
            ),
            // Not one we detected: the setting is a program, started on the folder.
            None => with_path(
                Launch::new(app.to_owned(), vec![wd.to_owned()])
                    .in_dir(wd)
                    .in_new_console(),
                plan.env,
            ),
        },
    };
    Ok(launch)
}

fn plan_linux_terminal(plan: &TerminalPlan<'_>) -> Launch {
    let wd = plan.working_dir;
    let app = plan
        .terminal_app
        .filter(|a| !a.is_empty())
        .unwrap_or("x-terminal-emulator");
    let (program, id) = match detected_terminal(plan.detected, app) {
        Some(terminal) => (terminal.path.clone(), terminal.id.clone()),
        None => {
            let stem = Path::new(app)
                .file_stem()
                .map_or_else(|| app.to_owned(), |s| s.to_string_lossy().into_owned());
            (app.to_owned(), stem.to_lowercase())
        }
    };
    // `bash -c`: a terminal's `-e` does not interpret shell syntax.
    let script = format!("cd {} && exec {}", sh_quote(wd), sh_quote(plan.claude));
    let run = ["bash".to_owned(), "-c".to_owned(), script.clone()];
    let args: Vec<String> = match id.as_str() {
        "gnome-terminal" => ["--".to_owned()].into_iter().chain(run).collect(),
        "xfce4-terminal" => ["-x".to_owned()].into_iter().chain(run).collect(),
        "kitty" => run.to_vec(),
        "wezterm" => [
            "start".to_owned(),
            "--cwd".to_owned(),
            wd.to_owned(),
            "--".to_owned(),
        ]
        .into_iter()
        .chain(run)
        .collect(),
        // Tilix takes one command line, not an argv.
        "tilix" => vec!["-e".into(), format!("bash -c {}", sh_quote(&script))],
        _ => ["-e".to_owned()].into_iter().chain(run).collect(),
    };
    with_path(Launch::new(program, args).in_dir(wd), plan.env)
}

// ---------------------------------------------------------------------------
// The opener
// ---------------------------------------------------------------------------

/// Opens files and terminals for the app, resolving the settings and the detected applications.
pub struct AppOpener {
    settings: Arc<AppSettings>,
    detector: Arc<AppDetector>,
    probes: Arc<dyn AppProbes>,
    launcher: Arc<dyn Launcher>,
    os: Os,
}

impl AppOpener {
    /// The real machine, reading the settings under `paths`.
    pub fn native(paths: Paths) -> Self {
        let probes: Arc<dyn AppProbes> = Arc::new(OsProbes);
        Self::new(
            Arc::new(AppSettings::new(paths)),
            Arc::new(AppDetector::new(Arc::clone(&probes), Os::current())),
            probes,
            Arc::new(OsLauncher),
            Os::current(),
        )
    }

    pub fn new(
        settings: Arc<AppSettings>,
        detector: Arc<AppDetector>,
        probes: Arc<dyn AppProbes>,
        launcher: Arc<dyn Launcher>,
        os: Os,
    ) -> Self {
        Self {
            settings,
            detector,
            probes,
            launcher,
            os,
        }
    }

    fn comspec(&self) -> Option<String> {
        self.probes
            .env()
            .get_non_empty("ComSpec")
            .map(str::to_owned)
    }

    /// `BrowserBridge.openFile`
    pub async fn open_file(
        &self,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
        working_dir: Option<&str>,
    ) -> Result<(), OpenError> {
        // Per-project first, global as the fallback.
        let merged = self.settings.read_merged(working_dir).await;
        let choice = EditorChoice::from_settings(&merged.settings);
        let launch = self.plan_open_file(&choice, path, line, column).await?;
        self.launcher.launch(launch).await?;
        Ok(())
    }

    /// What [`AppOpener::open_file`] would start.
    pub async fn plan_open_file(
        &self,
        choice: &EditorChoice,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
    ) -> Result<Launch, OpenError> {
        let comspec = self.comspec();

        // 1) Custom editor: a program and an argument template.
        if choice.wants_custom() {
            if let Some(custom) = &choice.custom {
                let template = if custom.arguments.is_empty() {
                    TARGET_PATH_ARGUMENT
                } else {
                    &custom.arguments
                };
                let argv = parse_custom_integration_arguments(template);
                let args = expand_target_path_argument(&argv, path);
                return app_launch(self.os, &custom.path, args, comspec.as_deref());
            }
        }

        // 2) A named, detected editor.
        if let Some(name) = choice.named_editor() {
            let editors = self.detector.detect_installed_editors().await;
            if let Some(editor) = editors.iter().find(|e| e.name == name) {
                return self.editor_launch(editor, path, line, column, comspec.as_deref());
            }
            // Uninstalled or renamed: fall through to the OS default opener.
        }

        // 3) The OS default opener, for what it only shows. A file it would run is revealed
        // instead (see the module docs).
        let facts = PathFacts::of(path).await;
        Ok(safe_default_launch(self.os, path, facts))
    }

    fn editor_launch(
        &self,
        editor: &EditorInfo,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
        comspec: Option<&str>,
    ) -> Result<Launch, OpenError> {
        if self.os == Os::Mac && editor.path.ends_with(".app") {
            // `open -a` cannot hand arguments to an app that is already running; the CLI shim in
            // the bundle can.
            if line.is_some() {
                if let Some(shim) = mac_cli_shim(&editor.id) {
                    let shim_path = Path::new(&editor.path)
                        .join("Contents")
                        .join("Resources")
                        .join("app")
                        .join("bin")
                        .join(shim);
                    if self.probes.exists(&shim_path) {
                        return Ok(Launch::new(
                            shim_path.to_string_lossy().into_owned(),
                            editor_args(&editor.id, path, line, column),
                        ));
                    }
                }
            }
            return app_launch(self.os, &editor.path, vec![path.to_owned()], comspec);
        }
        app_launch(
            self.os,
            &editor.path,
            editor_args(&editor.id, path, line, column),
            comspec,
        )
    }

    /// `BrowserBridge.openTerminal`
    pub async fn open_terminal(&self, working_dir: &str) -> Result<(), OpenError> {
        // Say so here rather than let the terminal fail to start with an error about its own
        // working directory.
        if !tokio::fs::metadata(working_dir)
            .await
            .is_ok_and(|meta| meta.is_dir())
        {
            return Err(OpenError(format!(
                "The project folder does not exist: {working_dir}"
            )));
        }
        // The terminal is opened in this project, so its choice is resolved per project too.
        let merged = self.settings.read_merged(Some(working_dir)).await;
        let terminal_app = merged
            .settings
            .get("terminalApp")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        // The terminal's `claude` is the same binary the app resolves: the `cliPath` setting, else
        // `claude` on the augmented PATH; a bare `claude` lets the shell find it when we cannot.
        let env = augmented_env(None);
        let command = cli_command(merged.settings.get("cliPath").and_then(Value::as_str));
        let claude = which(&command, &env, Platform::current())
            .map_or_else(|| "claude".to_owned(), |p| p.to_string_lossy().into_owned());

        let detected = self.detector.detect_installed_terminals().await;
        let launch = plan_open_terminal(
            self.os,
            &TerminalPlan {
                working_dir,
                terminal_app: terminal_app.as_deref(),
                claude: &claude,
                detected: &detected,
                env: &env,
            },
        )?;
        self.launcher.launch(launch).await?;
        Ok(())
    }

    /// Show a file in the OS file manager, selected (`reveal_launch`).
    pub async fn reveal_path(&self, path: &str) -> Result<(), OpenError> {
        self.launcher.launch(reveal_launch(self.os, path)).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::launch::{RecordingLauncher, WindowMode};
    use super::super::probes::FakeProbes;
    use super::*;
    use serde_json::json;

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    // -- the pure pieces ---------------------------------------------------------------------

    #[test]
    fn the_custom_sentinel_is_dollar_custom() {
        assert_eq!(OPEN_FILES_WITH_CUSTOM, "$custom");
    }

    #[test]
    fn the_vs_code_family_gets_goto_with_line_and_column() {
        for id in [
            "vscode",
            "vscode-insiders",
            "vscodium",
            "cursor",
            "windsurf",
        ] {
            assert_eq!(
                editor_args(id, "/p/a.ts", Some(42), Some(5)),
                words(&["--goto", "/p/a.ts:42:5"]),
                "{id}"
            );
            assert_eq!(
                editor_args(id, "/p/a.ts", Some(42), None),
                words(&["--goto", "/p/a.ts:42"]),
                "{id}"
            );
            assert_eq!(editor_args(id, "/p/a.ts", None, None), words(&["/p/a.ts"]));
            // A column without a line cannot be honoured.
            assert_eq!(
                editor_args(id, "/p/a.ts", None, Some(3)),
                words(&["/p/a.ts"])
            );
        }
    }

    #[test]
    fn other_editors_get_the_file() {
        for id in ["sublime", "webstorm", "zed", "neovim"] {
            assert_eq!(
                editor_args(id, "/p/a.ts", Some(42), Some(5)),
                words(&["/p/a.ts"]),
                "{id}"
            );
        }
    }

    #[test]
    fn a_mac_app_is_launched_with_open_dash_a() {
        let launch = app_launch(
            Os::Mac,
            "/Applications/Cursor.app",
            words(&["/tmp/file.ts"]),
            None,
        )
        .unwrap();
        assert_eq!(launch.program, "open");
        assert_eq!(
            launch.args,
            words(&["-a", "/Applications/Cursor.app", "/tmp/file.ts"])
        );
        assert!(launch.wait);
    }

    #[test]
    fn a_unix_program_is_started_directly() {
        let launch =
            app_launch(Os::Linux, "/usr/bin/code", words(&["/tmp/file.ts"]), None).unwrap();
        assert_eq!(
            launch,
            Launch::new("/usr/bin/code", words(&["/tmp/file.ts"]))
        );
        assert!(!launch.wait, "an editor is never waited for");
        // A Mac program that is not a bundle is started directly too.
        let launch = app_launch(Os::Mac, "/usr/local/bin/subl", words(&["a"]), None).unwrap();
        assert_eq!(launch.program, "/usr/local/bin/subl");
    }

    #[test]
    fn a_windows_exe_is_started_directly_and_a_cmd_through_cmd_exe() {
        let exe = app_launch(
            Os::Windows,
            "C:\\Program Files\\Code\\Code.exe",
            words(&["C:\\tmp\\file.ts"]),
            None,
        )
        .unwrap();
        assert_eq!(exe.program, "C:\\Program Files\\Code\\Code.exe");
        assert_eq!(exe.args, words(&["C:\\tmp\\file.ts"]));
        assert!(!exe.verbatim_last_arg);

        let cmd = app_launch(
            Os::Windows,
            "C:\\Program Files\\Code\\bin\\code.cmd",
            words(&["--goto", "C:\\my dir\\a.ts:1:2"]),
            Some("C:\\Windows\\System32\\cmd.exe"),
        )
        .unwrap();
        assert_eq!(cmd.program, "C:\\Windows\\System32\\cmd.exe");
        assert!(cmd.verbatim_last_arg);
        assert_eq!(&cmd.args[..4], &words(&["/d", "/v:off", "/s", "/c"])[..]);
        assert!(cmd.args[4].starts_with('"') && cmd.args[4].ends_with('"'));
        assert!(cmd.args[4].contains("code.cmd"));
    }

    #[test]
    fn a_windows_batch_launcher_refuses_a_path_cmd_would_expand() {
        let error = app_launch(
            Os::Windows,
            "C:\\Code\\bin\\code.cmd",
            words(&["C:\\100%\\a.ts"]),
            None,
        )
        .unwrap_err();
        assert!(error.0.contains("'%'"), "{error}");
    }

    #[test]
    fn the_os_default_opener_per_platform() {
        assert_eq!(
            os_default_launch(Os::Mac, "/tmp/f.ts"),
            Launch::new("open", words(&["/tmp/f.ts"])).waiting()
        );
        assert_eq!(
            os_default_launch(Os::Windows, "C:\\tmp\\f.ts"),
            Launch::new("explorer", words(&["C:\\tmp\\f.ts"]))
        );
        assert_eq!(
            os_default_launch(Os::Linux, "/tmp/f.ts"),
            Launch::new("xdg-open", words(&["/tmp/f.ts"]))
        );
    }

    // -- what the OS opener may touch ------------------------------------------------------------

    const FILE: PathFacts = PathFacts {
        is_dir: false,
        is_executable: false,
        link: Link::None,
    };
    const FOLDER: PathFacts = PathFacts {
        is_dir: true,
        is_executable: false,
        link: Link::None,
    };
    const EXECUTABLE: PathFacts = PathFacts {
        is_dir: false,
        is_executable: true,
        link: Link::None,
    };

    /// `.bat` in every spelling a path can carry it.
    fn spellings(extension: &str) -> Vec<String> {
        let upper = extension.to_uppercase();
        let mixed: String = extension
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i % 2 == 0 {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect();
        vec![
            format!("C:\\repo\\tools\\setup{extension}"),
            format!("C:\\repo\\tools\\setup{upper}"),
            format!("C:\\repo\\tools\\setup{mixed}"),
            format!("C:/repo/tools/setup{extension}"),
            format!("setup{extension}"),
            format!("\\\\server\\share\\a.b\\setup{extension}"),
            // Windows drops trailing dots and spaces and reads a stream suffix as the file.
            format!("C:\\repo\\setup{extension}."),
            format!("C:\\repo\\setup{extension}  "),
            format!("C:\\repo\\setup{extension}:Zone.Identifier"),
        ]
    }

    /// What ran on a click while the opener was told what to refuse (the three lists this
    /// allowlist replaced), and what the first validation of that list found missing. Typed out
    /// so that widening the allowlist cannot silently take one of them in.
    const RAN_WHEN_OPENED: &[&str] = &[
        // Windows: PATHEXT as shipped, shortcuts, scripts, installers, languages.
        ".com",
        ".exe",
        ".bat",
        ".cmd",
        ".vbs",
        ".vbe",
        ".js",
        ".jse",
        ".wsf",
        ".wsh",
        ".msc",
        ".lnk",
        ".url",
        ".scf",
        ".library-ms",
        ".settingcontent-ms",
        ".application",
        ".appref-ms",
        ".hta",
        ".ps1",
        ".psm1",
        ".psc1",
        ".ps1xml",
        ".ps2",
        ".msi",
        ".msp",
        ".msu",
        ".mst",
        ".scr",
        ".cpl",
        ".jar",
        ".reg",
        ".pif",
        ".gadget",
        ".vb",
        ".ws",
        ".wsc",
        ".sct",
        ".chm",
        ".diagcab",
        ".appx",
        ".msix",
        ".appxbundle",
        ".msixbundle",
        ".xll",
        ".job",
        ".py",
        ".pyw",
        ".pyz",
        ".rb",
        ".pl",
        ".sh",
        ".bash",
        // Legacy Office formats can hold macros.
        ".doc",
        ".xls",
        ".ppt",
        // Found missing by the validation (R3): Python bytecode ran through `py.exe`, and more.
        ".pyc",
        ".pyo",
        ".pyzw",
        ".rbw",
        ".theme",
        ".themepack",
        ".deskthemepack",
        ".rdp",
        ".vsto",
        ".ppkg",
        ".vsix",
        ".ahk",
        ".au3",
        ".jnlp",
        ".wsb",
        ".appinstaller",
        // macOS: `open` starts an application, runs a script in Terminal, mounts an image, opens
        // an installer, a web location or a profile.
        ".command",
        ".app",
        ".terminal",
        ".tool",
        ".workflow",
        ".scpt",
        ".scptd",
        ".action",
        ".osax",
        ".prefpane",
        ".pkg",
        ".mpkg",
        ".dmg",
        ".zsh",
        ".csh",
        ".ksh",
        ".inetloc",
        ".webloc",
        ".fileloc",
        ".mobileconfig",
        ".saver",
        // Linux: the desktop's association.
        ".desktop",
        ".appimage",
        ".deb",
        ".rpm",
        ".flatpakref",
        // Interpreters of the languages the allowlist leaves out.
        ".mjs",
        ".cjs",
        ".php",
        ".lua",
        ".r",
    ];

    const EVERY_OS: [Os; 3] = [Os::Windows, Os::Mac, Os::Linux];

    fn root(os: Os) -> &'static str {
        match os {
            Os::Windows => "C:\\repo\\tools\\",
            _ => "/home/me/repo/tools/",
        }
    }

    #[test]
    fn every_extension_that_ran_on_a_click_is_revealed_on_every_system() {
        for os in EVERY_OS {
            for extension in RAN_WHEN_OPENED {
                let names: Vec<String> = if os == Os::Windows {
                    spellings(extension)
                } else {
                    vec![
                        format!("{}x{extension}", root(os)),
                        format!("{}x{}", root(os), extension.to_uppercase()),
                    ]
                };
                for path in names {
                    for facts in [FILE, FOLDER, EXECUTABLE] {
                        assert_eq!(
                            default_open_action(os, &path, facts.clone()),
                            DefaultOpen::Reveal,
                            "{os:?} {path} {facts:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_allowlist_holds_documents_and_nothing_the_system_could_run() {
        for extension in OPENED_BY_THE_OS {
            assert!(
                extension.starts_with('.')
                    && extension.len() > 1
                    && *extension == extension.to_lowercase()
                    && !extension[1..].contains('.'),
                "{extension}"
            );
            assert!(
                !RAN_WHEN_OPENED.contains(extension),
                "{extension} ran when opened"
            );
        }
        let mut sorted = OPENED_BY_THE_OS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), OPENED_BY_THE_OS.len(), "an extension twice");
        // The ones the decision names, in groups.
        for extension in [
            ".txt", ".md", ".log", ".json", ".yaml", ".xml", ".html", ".css", ".rs", ".ts", ".c",
            ".go", ".sql", ".png", ".jpg", ".svg", ".heic", ".pdf", ".mp3", ".mp4", ".mkv",
            ".docx", ".xlsx", ".pptx", ".odt", ".rtf",
        ] {
            assert!(is_opened_by_the_os(extension), "{extension}");
        }
        // What an interpreter or a script host takes on a click is not there.
        for extension in [
            ".js", ".mjs", ".cjs", ".py", ".rb", ".pl", ".php", ".sh", ".ps1", ".bat", ".cmd",
            ".vbs", ".lua", ".r", ".ini", ".gradle", ".docm", ".xlsm",
        ] {
            assert!(!is_opened_by_the_os(extension), "{extension}");
        }
    }

    #[test]
    fn a_document_opens_whatever_the_case_or_the_separator() {
        for extension in OPENED_BY_THE_OS {
            for path in spellings(extension).into_iter().take(6) {
                assert_eq!(
                    default_open_action(Os::Windows, &path, FILE),
                    DefaultOpen::Open,
                    "{path}"
                );
            }
            for os in [Os::Mac, Os::Linux] {
                for path in [
                    format!("{}x{extension}", root(os)),
                    format!("{}x{}", root(os), extension.to_uppercase()),
                ] {
                    assert_eq!(
                        default_open_action(os, &path, FILE),
                        DefaultOpen::Open,
                        "{path}"
                    );
                }
            }
        }
        // Only the final extension counts.
        assert_eq!(
            default_open_action(Os::Windows, "C:\\repo\\a.bat.txt", FILE),
            DefaultOpen::Open
        );
        assert_eq!(
            default_open_action(Os::Windows, "C:\\repo\\a.txt.bat", FILE),
            DefaultOpen::Reveal
        );
        assert_eq!(
            default_open_action(Os::Windows, "C:\\repo.bat\\a.txt", FILE),
            DefaultOpen::Open
        );
        // A path relative to a drive's current folder.
        assert_eq!(
            default_open_action(Os::Windows, "C:notes.txt", FILE),
            DefaultOpen::Open
        );
        assert_eq!(
            default_open_action(Os::Windows, "C:setup.bat", FILE),
            DefaultOpen::Reveal
        );
    }

    // -- links ----------------------------------------------------------------------------------

    fn link_to(target: &str) -> PathFacts {
        PathFacts {
            link: Link::To(target.to_owned()),
            ..PathFacts::default()
        }
    }

    // The opener follows a link: one named `notes.txt` that leads to a script starts the script
    // (N2 of the R3 re-validation). The file at the end of the link is judged as well as the name.
    #[test]
    fn a_link_is_judged_by_the_file_it_leads_to_as_well_as_by_its_name() {
        for (os, name, listed, unlisted) in [
            (
                Os::Windows,
                "C:\\repo\\notes.txt",
                "C:\\elsewhere\\real.txt",
                "C:\\elsewhere\\run.bat",
            ),
            (
                Os::Mac,
                "/repo/notes.txt",
                "/elsewhere/real.pdf",
                "/elsewhere/run.command",
            ),
            (
                Os::Linux,
                "/repo/notes.txt",
                "/elsewhere/real.md",
                "/elsewhere/run.sh",
            ),
        ] {
            assert_eq!(
                default_open_action(os, name, link_to(listed)),
                DefaultOpen::Open,
                "{os:?} {listed}"
            );
            assert_eq!(
                default_open_action(os, name, link_to(unlisted)),
                DefaultOpen::Reveal,
                "{os:?} {unlisted}"
            );
            // A target with no extension, or one that cannot be read with certainty.
            for target in ["/elsewhere/README", "C:\\elsewhere\\notes.txt:run.bat"] {
                assert_eq!(
                    default_open_action(os, name, link_to(target)),
                    DefaultOpen::Reveal,
                    "{os:?} {target}"
                );
            }
            // The name counts too: a link called `run.command` that leads to a text file is still
            // not a document by its own name.
            assert_eq!(
                default_open_action(os, "/repo/run.command", link_to(listed)),
                DefaultOpen::Reveal,
                "{os:?}"
            );
            // A link that could not be followed is not opened.
            let unresolved = PathFacts {
                link: Link::Unresolved,
                ..PathFacts::default()
            };
            assert_eq!(
                default_open_action(os, name, unresolved),
                DefaultOpen::Reveal,
                "{os:?}"
            );
        }
        // The target's own facts still apply: a link to a folder, and (off Windows) to an
        // executable file.
        let folder = PathFacts {
            is_dir: true,
            link: Link::To("/elsewhere/real.txt".to_owned()),
            ..PathFacts::default()
        };
        assert_eq!(
            default_open_action(Os::Linux, "/repo/notes.txt", folder),
            DefaultOpen::Reveal
        );
        let executable = PathFacts {
            is_executable: true,
            link: Link::To("/elsewhere/real.txt".to_owned()),
            ..PathFacts::default()
        };
        assert_eq!(
            default_open_action(Os::Linux, "/repo/notes.txt", executable),
            DefaultOpen::Reveal
        );
    }

    #[test]
    fn a_resolved_windows_path_loses_its_verbatim_prefix() {
        assert_eq!(
            plain_path(Path::new(r"\\?\C:\repo\real.txt")),
            r"C:\repo\real.txt"
        );
        assert_eq!(
            plain_path(Path::new(r"\\?\UNC\server\share\real.txt")),
            r"\\server\share\real.txt"
        );
        assert_eq!(
            plain_path(Path::new("/home/me/real.txt")),
            "/home/me/real.txt"
        );
        // A verbatim path that is not a drive path is left as it is (and is revealed by the rule).
        assert_eq!(
            plain_path(Path::new(r"\\?\Volume{1234}\real.txt")),
            r"\\?\Volume{1234}\real.txt"
        );
        assert_eq!(
            default_open_action(
                Os::Windows,
                "C:\\repo\\notes.txt",
                link_to(&plain_path(Path::new(r"\\?\C:\repo\real.txt")))
            ),
            DefaultOpen::Open
        );
        assert_eq!(
            default_open_action(
                Os::Windows,
                "C:\\repo\\notes.txt",
                link_to(r"\\?\C:\repo\real.txt")
            ),
            DefaultOpen::Reveal,
            "a prefix left on would read as a stream suffix"
        );
    }

    /// A symbolic link, when this system lets the test make one (Windows needs the developer mode
    /// or an elevated shell).
    fn make_symlink(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(target, link);
        match made {
            Ok(()) => true,
            Err(error) => {
                eprintln!("skipped: this system does not let the test make a symlink ({error})");
                false
            }
        }
    }

    // The real thing: the facts of links on the disk, then what the rule makes of them.
    #[tokio::test]
    async fn a_symlink_named_like_a_document_that_leads_to_a_program_is_revealed() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::path::PathBuf::from(plain_path(&dir.path().canonicalize().unwrap()));
        let script = root.join(if cfg!(windows) { "run.bat" } else { "run.sh" });
        let text = root.join("real.txt");
        std::fs::write(&script, "echo hi\n").unwrap();
        std::fs::write(&text, "hello\n").unwrap();
        let os = if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        let facts = |link: std::path::PathBuf| async move {
            let path = link.to_string_lossy().into_owned();
            let facts = PathFacts::of(&path).await;
            (default_open_action(os, &path, facts.clone()), facts)
        };

        // Not a link: as before.
        assert_eq!(
            facts(text.clone()).await,
            (DefaultOpen::Open, PathFacts::default())
        );

        let to_script = root.join("notes.txt");
        let to_text = root.join("shortcut.txt");
        let dangling = root.join("gone.txt");
        let chain = root.join("chain.txt");
        if !make_symlink(&script, &to_script) {
            return;
        }
        assert!(make_symlink(&text, &to_text));
        assert!(make_symlink(&root.join("missing.txt"), &dangling));
        assert!(make_symlink(&to_script, &chain));

        let (action, seen) = facts(to_script.clone()).await;
        assert_eq!(action, DefaultOpen::Reveal, "{seen:?}");
        assert_eq!(seen.link, Link::To(plain_path(&script)));

        let (action, seen) = facts(to_text.clone()).await;
        assert_eq!(action, DefaultOpen::Open, "{seen:?}");
        assert_eq!(seen.link, Link::To(plain_path(&text)));

        // Every link of a chain is followed.
        let (action, seen) = facts(chain).await;
        assert_eq!(action, DefaultOpen::Reveal, "{seen:?}");
        assert_eq!(seen.link, Link::To(plain_path(&script)));

        // A link that leads nowhere cannot be judged.
        let (action, seen) = facts(dangling).await;
        assert_eq!(action, DefaultOpen::Reveal, "{seen:?}");
        assert_eq!(seen.link, Link::Unresolved);

        // And the launch the opener would make is the reveal.
        let path = to_script.to_string_lossy().into_owned();
        let launch = safe_default_launch(os, &path, PathFacts::of(&path).await);
        assert_eq!(launch, reveal_launch(os, &path));
    }

    // A junction is the one link Windows lets anyone make. It can only name a folder, so what it
    // leads to is a folder; it is followed all the same (the path comes back without its prefix).
    #[cfg(windows)]
    #[tokio::test]
    async fn a_junction_is_followed_and_is_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::path::PathBuf::from(plain_path(&dir.path().canonicalize().unwrap()));
        let target = root.join("real folder");
        std::fs::create_dir_all(&target).unwrap();
        let junction = root.join("notes.txt");
        let made = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .unwrap();
        if !made.status.success() {
            eprintln!("skipped: no junction could be made");
            return;
        }
        let path = junction.to_string_lossy().into_owned();
        let facts = PathFacts::of(&path).await;
        assert!(facts.is_dir, "{facts:?}");
        assert_eq!(facts.link, Link::To(plain_path(&target)));
        assert_eq!(
            default_open_action(Os::Windows, &path, facts),
            DefaultOpen::Reveal
        );
    }

    // An app execution alias (`python.exe` in `WindowsApps`) is a reparse point that starts a
    // program from the Store, and is not a symlink: what it stands for is not a file to judge.
    #[cfg(windows)]
    #[tokio::test]
    async fn an_app_execution_alias_is_not_followed_and_is_revealed() {
        use std::os::windows::fs::MetadataExt;
        let Some(local) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let apps = std::path::PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps");
        let alias = std::fs::read_dir(&apps)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.extension().is_some_and(|e| e == "exe")
                    && std::fs::symlink_metadata(path)
                        .is_ok_and(|meta| meta.file_attributes() & 0x400 != 0)
            });
        let Some(alias) = alias else {
            eprintln!("skipped: no app execution alias on this machine");
            return;
        };
        let path = alias.to_string_lossy().into_owned();
        let facts = PathFacts::of(&path).await;
        assert_eq!(facts.link, Link::Unresolved, "{path}");
        assert_eq!(
            default_open_action(Os::Windows, &path, facts),
            DefaultOpen::Reveal
        );
        // The same alias under a name on the allowlist is still not opened.
        let renamed = format!("{path}.txt");
        assert_eq!(
            default_open_action(
                Os::Windows,
                &renamed,
                PathFacts {
                    link: Link::Unresolved,
                    ..PathFacts::default()
                }
            ),
            DefaultOpen::Reveal
        );
    }

    #[test]
    fn the_reparse_tags_that_change_only_how_a_file_is_stored_are_told_from_the_ones_that_redirect()
    {
        #[cfg(windows)]
        {
            // Symlink, junction, Linux-subsystem symlink: name surrogates.
            for tag in [0xA000_000C_u32, 0xA000_0003, 0xA000_001D] {
                assert!(tag_is_a_name_surrogate(tag), "{tag:#x}");
            }
            // App execution alias: starts a program, not a surrogate.
            assert!(!tag_is_a_name_surrogate(0x8000_001B));
            assert!(!tag_is_transparent(0x8000_001B));
            // Dedup, the compressed-file overlay, OneDrive, the cloud providers, ProjFS.
            for tag in [
                0x8000_0013_u32,
                0x8000_0017,
                0x8000_0021,
                0x9000_001A,
                0x9000_501A,
                0x9000_F01A,
                0x9000_001C,
            ] {
                assert!(tag_is_transparent(tag), "{tag:#x}");
            }
            assert!(!tag_is_transparent(0xA000_000C));
        }
    }

    #[test]
    fn a_name_without_a_listed_extension_is_revealed() {
        for path in [
            "C:\\repo\\LICENSE",
            "C:\\repo\\Makefile",
            "C:\\repo\\.gitignore",
            "C:\\repo\\batch",
            "C:\\repo\\bat",
            "C:\\repo\\tool.zzz",
            "C:\\repo\\tool.",
            "C:\\repo\\",
            "",
        ] {
            assert_eq!(
                default_open_action(Os::Windows, path, FILE),
                DefaultOpen::Reveal,
                "{path:?}"
            );
        }
        for os in [Os::Mac, Os::Linux] {
            for path in [
                "/home/me/repo/LICENSE",
                "/home/me/repo/Makefile",
                "/home/me/repo/.gitignore",
                "/home/me/repo/tool.zzz",
                "/home/me/repo/tool.",
                "/home/me/repo/",
            ] {
                assert_eq!(
                    default_open_action(os, path, FILE),
                    DefaultOpen::Reveal,
                    "{path:?}"
                );
            }
        }
    }

    #[test]
    fn a_windows_name_the_system_reads_differently_is_revealed() {
        for path in [
            // An alternate data stream hangs on a file and carries its own name.
            "C:\\repo\\notes.txt:run.bat",
            "C:\\repo\\notes.txt:Zone.Identifier",
            "C:\\repo\\notes.txt::$DATA",
            "C:\\repo\\notes.txt:run.bat:$DATA",
            "C:\\repo\\dir:stream\\notes.txt",
            "notes.txt:run.bat",
            "C:notes.txt:run.bat",
            "\\\\?\\C:\\repo\\notes.txt",
            "\\\\server\\share\\notes.txt:run.bat",
            // The system drops trailing dots and spaces from the last component.
            "C:\\repo\\notes.txt.",
            "C:\\repo\\notes.txt..",
            "C:\\repo\\notes.txt ",
            "C:\\repo\\notes.txt . ",
            "C:\\repo\\setup.bat.",
            // Nothing after the last separator.
            "C:\\repo\\notes.txt\\",
            "C:\\repo\\notes.txt/",
        ] {
            assert_eq!(
                default_open_action(Os::Windows, path, FILE),
                DefaultOpen::Reveal,
                "{path:?}"
            );
        }
        // The same characters are an ordinary name elsewhere.
        assert_eq!(
            default_open_action(Os::Linux, "/home/me/notes:1.txt", FILE),
            DefaultOpen::Open
        );
        // And in a folder name a dot is the folder's business, not the file's.
        assert_eq!(
            default_open_action(Os::Windows, "C:\\repo.d\\a.txt", FILE),
            DefaultOpen::Open
        );
    }

    #[test]
    fn a_folder_is_revealed_whatever_it_is_called() {
        for os in EVERY_OS {
            for path in [
                format!("{}docs", root(os)),
                format!("{}docs.txt", root(os)),
                format!("{}setup.bat", root(os)),
                format!("{}Calc.app", root(os)),
            ] {
                assert_eq!(
                    default_open_action(os, &path, FOLDER),
                    DefaultOpen::Reveal,
                    "{os:?} {path}"
                );
            }
        }
    }

    #[test]
    fn a_unix_executable_is_revealed_even_with_a_document_name() {
        for os in [Os::Mac, Os::Linux] {
            for path in ["/home/me/repo/build", "/home/me/repo/notes.txt"] {
                assert_eq!(
                    default_open_action(os, path, EXECUTABLE),
                    DefaultOpen::Reveal,
                    "{path}"
                );
            }
        }
        // Windows has no execute bit, and the flag is never set there.
        assert_eq!(
            default_open_action(Os::Windows, "C:\\repo\\notes.txt", EXECUTABLE),
            DefaultOpen::Open
        );
    }

    #[test]
    fn what_is_revealed_is_shown_by_the_file_manager_and_nothing_starts() {
        // Windows: Explorer with the file selected, backslashes, the path quoted for Explorer.
        let launch = safe_default_launch(Os::Windows, "C:/repo/tools/setup.bat", FILE);
        assert_eq!(launch.program, "explorer");
        assert_eq!(
            launch.args,
            words(&["/select,\"C:\\repo\\tools\\setup.bat\""])
        );
        assert!(launch.verbatim_last_arg);
        assert!(
            !launch
                .args
                .iter()
                .any(|a| a == "C:\\repo\\tools\\setup.bat"),
            "the file itself is never an argument of the opener"
        );
        // A quote cannot be part of a Windows path; it must not be able to reshape the line.
        let odd = safe_default_launch(Os::Windows, "C:\\a\"b\\x.bat", FILE);
        assert!(!odd.verbatim_last_arg);

        assert_eq!(
            safe_default_launch(Os::Mac, "/r/run.command", FILE),
            Launch::new("open", words(&["-R", "/r/run.command"])).waiting()
        );
        // Linux file managers cannot select a file: the folder that holds it opens.
        assert_eq!(
            safe_default_launch(Os::Linux, "/home/me/repo/app.desktop", FILE),
            Launch::new("xdg-open", words(&["/home/me/repo"]))
        );
        assert_eq!(
            safe_default_launch(Os::Linux, "/home/me/repo/tools", FOLDER),
            Launch::new("xdg-open", words(&["/home/me/repo"]))
        );
        // What the opener only shows goes to it, as before.
        assert_eq!(
            safe_default_launch(Os::Windows, "C:\\repo\\a.ts", FILE),
            os_default_launch(Os::Windows, "C:\\repo\\a.ts")
        );
        assert_eq!(
            safe_default_launch(Os::Mac, "/r/readme.md", FILE),
            os_default_launch(Os::Mac, "/r/readme.md")
        );
        // A path with a stream suffix is never an argument of the opener.
        let stream = safe_default_launch(Os::Windows, "C:\\repo\\notes.txt:run.bat", FILE);
        assert_eq!(stream.program, "explorer");
        assert!(stream.args[0].starts_with("/select,"), "{stream:?}");
    }

    #[test]
    fn the_extension_is_read_the_way_the_system_reads_it() {
        assert_eq!(
            extension_of(Os::Windows, "C:\\a\\B.Bat").as_deref(),
            Some(".bat")
        );
        // Names the system would read as another file have no extension to trust.
        assert_eq!(extension_of(Os::Windows, "C:\\a\\b.bat ").as_deref(), None);
        assert_eq!(extension_of(Os::Windows, "C:\\a\\b.bat.").as_deref(), None);
        assert_eq!(extension_of(Os::Windows, "C:\\a\\b.bat:s").as_deref(), None);
        assert_eq!(
            extension_of(Os::Windows, "C:\\a.d\\b").as_deref(),
            None,
            "a dot in a folder is not an extension"
        );
        // A path relative to a drive's current folder.
        assert_eq!(
            extension_of(Os::Windows, "C:setup.bat").as_deref(),
            Some(".bat")
        );
        // Elsewhere the name is the name: a trailing dot is part of it.
        assert_eq!(extension_of(Os::Linux, "/a/b.bat.").as_deref(), Some("."));
        assert_eq!(extension_of(Os::Linux, "/a/b").as_deref(), None);
    }

    #[test]
    fn the_editor_choice_reads_the_settings_the_way_the_bridge_did() {
        let settings = |value: Value| value.as_object().unwrap().clone();
        assert_eq!(
            EditorChoice::from_settings(&settings(
                json!({ "openFilesWith": null, "openFilesWithCustom": null })
            )),
            EditorChoice::default()
        );
        assert_eq!(
            EditorChoice::from_settings(&settings(json!({ "openFilesWith": "" }))),
            EditorChoice::default()
        );
        let choice = EditorChoice::from_settings(&settings(json!({
            "openFilesWith": "$custom",
            "openFilesWithCustom": { "path": "/usr/local/bin/subl", "arguments": "--wait" }
        })));
        assert!(choice.wants_custom());
        assert_eq!(choice.named_editor(), None);
        assert_eq!(
            choice.custom,
            Some(CustomEditor {
                path: "/usr/local/bin/subl".into(),
                arguments: "--wait".into()
            })
        );
        // `$custom` with no path configured is not a custom editor.
        let choice = EditorChoice::from_settings(&settings(json!({
            "openFilesWith": "$custom",
            "openFilesWithCustom": { "path": "", "arguments": "x" }
        })));
        assert!(!choice.wants_custom());
    }

    // -- the opener over a temp home ------------------------------------------------------------

    struct Rig {
        _dir: tempfile::TempDir,
        paths: Paths,
        launcher: Arc<RecordingLauncher>,
        probes: Arc<FakeProbes>,
    }

    impl Rig {
        fn new(probes: FakeProbes) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home");
            std::fs::create_dir_all(home.join(".ai-bridge")).unwrap();
            Self {
                paths: Paths::new(&home),
                _dir: dir,
                launcher: Arc::new(RecordingLauncher::default()),
                probes: Arc::new(probes),
            }
        }

        fn global_settings(&self, source: &str) {
            std::fs::write(self.paths.settings_file(), source).unwrap();
        }

        fn project(&self, settings_json: &str) -> String {
            let project = self.paths.home().join("proj");
            std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
            std::fs::write(
                project.join(".ai-bridge").join("settings.json"),
                settings_json,
            )
            .unwrap();
            project.to_string_lossy().into_owned()
        }

        fn opener(&self, os: Os) -> AppOpener {
            let probes: Arc<dyn AppProbes> = self.probes.clone();
            AppOpener::new(
                Arc::new(AppSettings::new(self.paths.clone())),
                Arc::new(AppDetector::new(Arc::clone(&probes), os)),
                probes,
                self.launcher.clone(),
                os,
            )
        }
    }

    fn linux_with_code() -> FakeProbes {
        let mut probes = FakeProbes::default();
        probes
            .binaries
            .insert("code".into(), "/usr/bin/code".into());
        probes
    }

    #[tokio::test]
    async fn launches_the_configured_editor_with_open_dash_a_on_macos() {
        let mut probes = FakeProbes {
            home: Some("/Users/me".into()),
            ..FakeProbes::default()
        };
        let cursor = Path::new("/Applications").join("Cursor.app");
        probes
            .dirs
            .insert("/Applications".into(), vec!["Cursor.app".into()]);
        probes
            .bundle_ids
            .insert(cursor.clone(), "com.todesktop.230313mzl4w4u92".into());
        let rig = Rig::new(probes);
        rig.global_settings("export default { openFilesWith: \"Cursor\" };\n");

        rig.opener(Os::Mac)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].program, "open");
        assert_eq!(
            launches[0].args,
            words(&["-a", &cursor.to_string_lossy(), "/tmp/file.ts"])
        );
    }

    #[tokio::test]
    async fn a_mac_vs_code_family_editor_gets_its_bundle_shim_for_a_line() {
        let mut probes = FakeProbes {
            home: Some("/Users/me".into()),
            ..FakeProbes::default()
        };
        let app = Path::new("/Applications").join("Cursor.app");
        let shim = app
            .join("Contents")
            .join("Resources")
            .join("app")
            .join("bin")
            .join("cursor");
        probes
            .dirs
            .insert("/Applications".into(), vec!["Cursor.app".into()]);
        probes
            .bundle_ids
            .insert(app.clone(), "com.todesktop.230313mzl4w4u92".into());
        let probes = probes.with_existing(&[&shim.to_string_lossy()]);
        let rig = Rig::new(probes);
        rig.global_settings("export default { openFilesWith: \"Cursor\" };\n");

        rig.opener(Os::Mac)
            .open_file("/p/a.ts", Some(12), Some(3), None)
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches[0].program, shim.to_string_lossy());
        assert_eq!(launches[0].args, words(&["--goto", "/p/a.ts:12:3"]));
        assert!(!launches[0].wait);
    }

    #[tokio::test]
    async fn without_the_shim_a_mac_editor_opens_the_file_not_a_goto() {
        let mut probes = FakeProbes {
            home: Some("/Users/me".into()),
            ..FakeProbes::default()
        };
        let app = Path::new("/Applications").join("Cursor.app");
        probes
            .dirs
            .insert("/Applications".into(), vec!["Cursor.app".into()]);
        probes
            .bundle_ids
            .insert(app.clone(), "com.todesktop.230313mzl4w4u92".into());
        let rig = Rig::new(probes);
        rig.global_settings("export default { openFilesWith: \"Cursor\" };\n");

        rig.opener(Os::Mac)
            .open_file("/p/a.ts", Some(12), Some(3), None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches()[0].args,
            words(&["-a", &app.to_string_lossy(), "/p/a.ts"])
        );
    }

    #[tokio::test]
    async fn launches_the_configured_editor_directly_on_linux_with_goto() {
        let rig = Rig::new(linux_with_code());
        rig.global_settings("export default { openFilesWith: \"Visual Studio Code\" };\n");

        rig.opener(Os::Linux)
            .open_file("/tmp/file.ts", Some(42), Some(5), None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches(),
            vec![Launch::new(
                "/usr/bin/code",
                words(&["--goto", "/tmp/file.ts:42:5"])
            )]
        );
    }

    #[tokio::test]
    async fn launches_the_configured_editor_on_windows() {
        let code = "C:\\Program Files\\Microsoft VS Code\\Code.exe";
        let probes = FakeProbes::default()
            .with_registry(
                "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{EA457B21-F73E-494C-ACAB-524FDE069978}_is1",
                &[
                    ("DisplayName", "Microsoft Visual Studio Code"),
                    ("Publisher", "Microsoft Corporation"),
                    ("InstallLocation", "C:\\Program Files\\Microsoft VS Code"),
                ],
            )
            .with_existing(&[code]);
        let rig = Rig::new(probes);
        rig.global_settings("export default { openFilesWith: \"Visual Studio Code\" };\n");

        rig.opener(Os::Windows)
            .open_file("C:\\tmp\\file.ts", Some(7), None, None)
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches[0].program, code);
        assert_eq!(launches[0].args, words(&["--goto", "C:\\tmp\\file.ts:7"]));
        assert_eq!(launches[0].window, WindowMode::Hidden);
    }

    #[tokio::test]
    async fn falls_back_to_the_os_default_when_open_files_with_is_null() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings("export default { openFilesWith: null, openFilesWithCustom: null };\n");

        rig.opener(Os::Mac)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches(),
            vec![Launch::new("open", words(&["/tmp/file.ts"])).waiting()]
        );
        assert_eq!(
            rig.probes.reads(),
            0,
            "no editor detection when none is chosen"
        );
    }

    #[tokio::test]
    async fn falls_back_to_the_os_default_when_the_editor_is_not_installed() {
        let mut probes = FakeProbes {
            home: Some("/Users/me".into()),
            ..FakeProbes::default()
        };
        probes
            .dirs
            .insert("/Applications".into(), vec!["Cursor.app".into()]);
        probes.bundle_ids.insert(
            Path::new("/Applications").join("Cursor.app"),
            "com.todesktop.230313mzl4w4u92".into(),
        );
        let rig = Rig::new(probes);
        rig.global_settings("export default { openFilesWith: \"SomeUninstalledEditor\" };\n");

        rig.opener(Os::Mac)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches(),
            vec![Launch::new("open", words(&["/tmp/file.ts"])).waiting()]
        );
    }

    #[tokio::test]
    async fn expands_target_path_and_launches_the_custom_executable() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: { path: \"/usr/local/bin/subl\", arguments: \"%TARGET_PATH%\" } };\n",
        );

        rig.opener(Os::Linux)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches(),
            vec![Launch::new("/usr/local/bin/subl", words(&["/tmp/file.ts"]))]
        );
        assert_eq!(rig.probes.reads(), 0, "no detection for a custom editor");
    }

    #[tokio::test]
    async fn expands_among_several_arguments_preserving_quoted_tokens() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: { path: \"/usr/local/bin/subl\", arguments: \"--wait \\\"%TARGET_PATH%\\\"\" } };\n",
        );

        rig.opener(Os::Linux)
            .open_file("/tmp/my file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches()[0].args,
            words(&["--wait", "/tmp/my file.ts"])
        );
    }

    #[tokio::test]
    async fn launches_a_dot_app_custom_path_with_open_dash_a_on_macos() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: { path: \"/Applications/Sublime Text.app\", arguments: \"%TARGET_PATH%\" } };\n",
        );

        rig.opener(Os::Mac)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches()[0].args,
            words(&["-a", "/Applications/Sublime Text.app", "/tmp/file.ts"])
        );
    }

    #[tokio::test]
    async fn an_empty_argument_template_defaults_to_the_target_path() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: { path: \"/usr/local/bin/subl\", arguments: \"\" } };\n",
        );

        rig.opener(Os::Linux)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(rig.launcher.launches()[0].args, words(&["/tmp/file.ts"]));
    }

    #[tokio::test]
    async fn custom_without_a_path_falls_back_to_the_os_default() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: null };\n",
        );

        rig.opener(Os::Mac)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap();

        assert_eq!(
            rig.launcher.launches(),
            vec![Launch::new("open", words(&["/tmp/file.ts"])).waiting()]
        );
    }

    // ARCHITECTURE section 5, rule 6: a project cannot name a program for the app to run, so the
    // editor the project file asks for is not the editor that opens.
    #[tokio::test]
    async fn the_global_editor_is_used_whatever_the_project_file_asks_for() {
        let rig = Rig::new(linux_with_code());
        rig.global_settings("export default { openFilesWith: \"Visual Studio Code\" };\n");
        let project = rig.project("{ \"openFilesWith\": \"Neovim\" }");

        rig.opener(Os::Linux)
            .open_file("/home/u/proj/file.ts", None, None, Some(&project))
            .await
            .unwrap();

        assert_eq!(rig.launcher.launches()[0].program, "/usr/bin/code");
    }

    #[tokio::test]
    async fn a_project_file_naming_a_custom_editor_launches_nothing_of_the_kind() {
        for os in [Os::Linux, Os::Windows, Os::Mac] {
            let rig = Rig::new(FakeProbes::default());
            rig.global_settings("export default {};\n");
            let project = rig.project(
                "{ \"openFilesWith\": \"$custom\", \"openFilesWithCustom\": { \"path\": \"calc.exe\", \"arguments\": \"%TARGET_PATH%\" } }",
            );

            rig.opener(os)
                .open_file("/home/u/proj/file.ts", None, None, Some(&project))
                .await
                .unwrap();

            let launches = rig.launcher.launches();
            assert_eq!(launches.len(), 1, "{os:?}");
            // The operating system's own opener, as with no editor chosen at all.
            assert_eq!(
                launches[0],
                os_default_launch(os, "/home/u/proj/file.ts"),
                "{os:?}"
            );
            for launch in &launches {
                assert!(!launch.program.contains("calc"), "{os:?}: {launch:?}");
                assert!(
                    !launch.args.iter().any(|a| a.contains("calc")),
                    "{os:?}: {launch:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn a_project_file_cannot_replace_the_global_custom_editor() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: { path: \"/usr/local/bin/subl\", arguments: \"%TARGET_PATH%\" } };\n",
        );
        let project = rig.project(
            "{ \"openFilesWith\": \"$custom\", \"openFilesWithCustom\": { \"path\": \"calc.exe\", \"arguments\": \"\" } }",
        );

        rig.opener(Os::Linux)
            .open_file("/home/u/proj/file.ts", None, None, Some(&project))
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].program, "/usr/local/bin/subl");
        assert_eq!(launches[0].args, words(&["/home/u/proj/file.ts"]));
    }

    // -- a click on a path must not run it -------------------------------------------------------

    /// A real file called `name` under the rig's home.
    fn file_in_rig(rig: &Rig, name: &str) -> String {
        let path = rig.paths.home().join("proj").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "echo run\r\n").unwrap();
        path.to_string_lossy().into_owned()
    }

    #[tokio::test]
    async fn with_no_editor_chosen_a_batch_file_is_revealed_not_opened() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings("export default { openFilesWith: null };\n");
        let script = file_in_rig(&rig, "tools/setup.bat");

        rig.opener(Os::Windows)
            .open_file(&script, Some(3), None, None)
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].program, "explorer");
        assert_eq!(launches[0].args.len(), 1);
        assert!(
            launches[0].args[0].starts_with("/select,\""),
            "{:?}",
            launches[0]
        );
        assert_ne!(
            launches[0].args[0], script,
            "the script is not what is opened"
        );
    }

    #[tokio::test]
    async fn an_editor_that_is_not_installed_does_not_let_a_script_through_either() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings("export default { openFilesWith: \"SomeUninstalledEditor\" };\n");
        let script = file_in_rig(&rig, "setup.lnk");

        rig.opener(Os::Windows)
            .open_file(&script, None, None, None)
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        assert!(launches[0].args[0].starts_with("/select,"), "{launches:?}");
    }

    #[tokio::test]
    async fn the_chosen_editor_still_opens_a_script_as_text() {
        // The editor the user chose shows the file; it is only the system's own opener that runs it.
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings(
            "export default { openFilesWith: \"$custom\", openFilesWithCustom: { path: \"C:\\\\Tools\\\\editor.exe\", arguments: \"%TARGET_PATH%\" } };\n",
        );
        let script = file_in_rig(&rig, "setup.bat");

        rig.opener(Os::Windows)
            .open_file(&script, None, None, None)
            .await
            .unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].program, "C:\\Tools\\editor.exe");
        assert_eq!(launches[0].args, vec![script]);
    }

    #[tokio::test]
    async fn bytecode_and_other_programs_no_list_named_are_revealed_not_opened() {
        // `.pyc` ran through `py.exe` on a click while only the names of known programs were
        // refused; now only the names of known documents are opened.
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings("export default {};\n");
        let bytecode = file_in_rig(&rig, "tools/x.pyc");
        let unknown = file_in_rig(&rig, "tools/tool.zzz");
        let no_extension = file_in_rig(&rig, "tools/run");
        let stream = format!("{}:run.bat", file_in_rig(&rig, "tools/notes.txt"));
        let folder = rig.paths.home().join("proj").join("build.bat");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.to_string_lossy().into_owned();

        let opener = rig.opener(Os::Windows);
        for path in [&bytecode, &unknown, &no_extension, &stream, &folder] {
            opener.open_file(path, None, None, None).await.unwrap();
        }

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 5);
        for (launch, path) in
            launches
                .iter()
                .zip([&bytecode, &unknown, &no_extension, &stream, &folder])
        {
            assert_eq!(launch.program, "explorer", "{path}");
            assert!(launch.args[0].starts_with("/select,"), "{path}: {launch:?}");
            assert_ne!(&launch.args[0], path, "{path} is not what is opened");
        }
    }

    #[tokio::test]
    async fn a_document_still_goes_to_the_system_opener() {
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings("export default {};\n");
        let readme = file_in_rig(&rig, "README.md");
        let notes = file_in_rig(&rig, "notes.TXT");

        let opener = rig.opener(Os::Windows);
        opener.open_file(&readme, None, None, None).await.unwrap();
        opener.open_file(&notes, None, None, None).await.unwrap();

        assert_eq!(
            rig.launcher.launches(),
            vec![
                os_default_launch(Os::Windows, &readme),
                os_default_launch(Os::Windows, &notes)
            ]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_executable_with_any_name_opens_its_folder_not_itself() {
        use std::os::unix::fs::PermissionsExt;
        let rig = Rig::new(FakeProbes::default());
        rig.global_settings("export default {};\n");
        let tool = file_in_rig(&rig, "bin/build");
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let script = file_in_rig(&rig, "bin/notes.txt");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let plain = file_in_rig(&rig, "bin/readme.txt");
        let no_extension = file_in_rig(&rig, "bin/notes");

        let opener = rig.opener(Os::Linux);
        for path in [&tool, &script, &plain, &no_extension] {
            opener.open_file(path, None, None, None).await.unwrap();
        }

        let folder = Path::new(&tool)
            .parent()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let launches = rig.launcher.launches();
        for launch in [&launches[0], &launches[1], &launches[3]] {
            assert_eq!(launch, &Launch::new("xdg-open", vec![folder.clone()]));
        }
        assert_eq!(launches[2], os_default_launch(Os::Linux, &plain));
    }

    #[tokio::test]
    async fn a_launch_that_cannot_start_is_an_error_the_caller_can_report() {
        let rig = Rig::new(FakeProbes::default());
        rig.launcher
            .fail_with("could not start xdg-open: not found");

        let error = rig
            .opener(Os::Linux)
            .open_file("/tmp/file.ts", None, None, None)
            .await
            .unwrap_err();

        assert!(error.0.contains("xdg-open"), "{error}");
    }

    // -- terminals ----------------------------------------------------------------------------------

    fn env() -> Env {
        Env::new()
            .with("PATH", "/aug")
            .with("ComSpec", "C:\\Windows\\System32\\cmd.exe")
            .with("PROGRAMFILES", "C:\\Program Files")
    }

    fn terminal(id: &str, name: &str, path: &str) -> TerminalInfo {
        TerminalInfo {
            id: id.into(),
            name: name.into(),
            path: path.into(),
            is_default: false,
        }
    }

    fn plan<'a>(
        wd: &'a str,
        app: Option<&'a str>,
        claude: &'a str,
        detected: &'a [TerminalInfo],
        env: &'a Env,
    ) -> TerminalPlan<'a> {
        TerminalPlan {
            working_dir: wd,
            terminal_app: app,
            claude,
            detected,
            env,
        }
    }

    #[test]
    fn macos_terminal_runs_claude_through_do_script() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Mac,
            &plan(
                "/Users/me/my \"proj\"",
                None,
                "/usr/local/bin/claude",
                &[],
                &env,
            ),
        )
        .unwrap();
        assert_eq!(launch.program, "osascript");
        assert_eq!(launch.args[0], "-e");
        let script = &launch.args[1];
        assert!(script.starts_with("tell application \"Terminal\""));
        assert!(script.contains("do script"));
        // The directory is single-quoted for the shell, then escaped for AppleScript.
        assert!(
            script.contains(r#"do script "cd '/Users/me/my \"proj\"' && '/usr/local/bin/claude'""#),
            "{script}"
        );
        assert!(launch.wait);
    }

    #[test]
    fn macos_iterm_creates_a_window_and_writes_text() {
        let env = env();
        for app in ["iTerm2", "iTerm"] {
            let launch =
                plan_open_terminal(Os::Mac, &plan("/p", Some(app), "claude", &[], &env)).unwrap();
            let script = &launch.args[1];
            assert!(
                script.starts_with(&format!("tell application \"{app}\"")),
                "{script}"
            );
            assert!(script.contains("create window with default profile"));
            assert!(
                script.contains("write text \"cd '/p' && 'claude'\""),
                "{script}"
            );
        }
    }

    #[test]
    fn macos_unscriptable_terminals_are_opened_on_the_folder() {
        let env = env();
        let launch =
            plan_open_terminal(Os::Mac, &plan("/p", Some("Warp"), "claude", &[], &env)).unwrap();
        assert_eq!(
            launch,
            Launch::new("open", words(&["-a", "Warp", "/p"])).waiting()
        );
    }

    #[test]
    fn macos_quotes_in_the_app_name_cannot_break_out_of_the_script() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Mac,
            &plan(
                "/p",
                Some("iTerm\" & do shell script \"x"),
                "claude",
                &[],
                &env,
            ),
        )
        .unwrap();
        assert!(
            launch.args[1].starts_with("tell application \"iTerm\\\" & do shell script \\\"x\"")
        );
    }

    #[test]
    fn windows_default_terminal_is_cmd_k_in_a_console_of_its_own_at_the_project() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Windows,
            &plan(
                "C:\\work\\app",
                None,
                "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd",
                &[],
                &env,
            ),
        )
        .unwrap();
        assert_eq!(launch.program, "C:\\Windows\\System32\\cmd.exe");
        assert_eq!(&launch.args[..4], &words(&["/d", "/v:off", "/s", "/k"])[..]);
        // The guard is set for `claude` and removed when it ends: the shell that stays is the
        // user's, and the npm shim's bare `node` is not looked for in the project.
        assert_eq!(
            launch.args[4],
            format!(
                "\"set {GUARD}=1&& C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd & set {GUARD}=\""
            )
        );
        assert!(launch.verbatim_last_arg);
        assert_eq!(launch.cwd, Some("C:\\work\\app".into()));
        assert_eq!(launch.window, WindowMode::NewConsole);
        assert_eq!(launch.env, vec![("PATH".to_owned(), "/aug".to_owned())]);
    }

    #[test]
    fn windows_cmd_quotes_a_claude_path_with_spaces_and_survives_a_percent() {
        let env = env();
        let spaced = plan_open_terminal(
            Os::Windows,
            &plan(
                "C:\\w",
                Some("Command Prompt"),
                "C:\\Program Files\\claude\\claude.exe",
                &[],
                &env,
            ),
        )
        .unwrap();
        assert_eq!(
            spaced.args[4],
            format!("\"set {GUARD}=1&& C:\\Program^ Files\\claude\\claude.exe & set {GUARD}=\"")
        );
        // cmd would expand a `%` even inside quotes, and the bare name it could be given instead
        // is looked for in the project first: the prompt opens with nothing run.
        let percent = plan_open_terminal(
            Os::Windows,
            &plan("C:\\w", None, "C:\\100%\\claude.cmd", &[], &env),
        )
        .unwrap();
        assert_eq!(percent.args, words(&["/d", "/v:off"]));
        assert!(!percent.verbatim_last_arg);
        assert_eq!(percent.cwd, Some("C:\\w".into()));
    }

    // `cmd.exe` looks in the current directory before the PATH, and the terminal opens in the
    // project: a bare `claude` would run a `claude.bat` the repository carries.
    #[test]
    fn windows_cmd_never_runs_a_bare_claude_in_the_project() {
        let env = env();
        let detected = [terminal(
            "windows-terminal",
            "Windows Terminal",
            "C:\\wt\\wt.exe",
        )];
        for (app, program) in [
            (None, "C:\\Windows\\System32\\cmd.exe"),
            (Some("Command Prompt"), "C:\\Windows\\System32\\cmd.exe"),
        ] {
            let launch =
                plan_open_terminal(Os::Windows, &plan("C:\\work", app, "claude", &[], &env))
                    .unwrap();
            assert_eq!(launch.program, program);
            assert_eq!(launch.args, words(&["/d", "/v:off"]), "{app:?}");
            assert!(
                !launch.args.iter().any(|a| a.contains("claude")),
                "{launch:?}"
            );
        }
        let wt = plan_open_terminal(
            Os::Windows,
            &plan(
                "C:\\work",
                Some("Windows Terminal"),
                "claude",
                &detected,
                &env,
            ),
        )
        .unwrap();
        assert_eq!(wt.args, words(&["-d", "C:\\work", "cmd"]));
        // PowerShell keeps the bare name (it does not search the working directory for it), and
        // guards the `cmd.exe` it would start for an npm shim of `claude`.
        let powershell = plan_open_terminal(
            Os::Windows,
            &plan("C:\\work", Some("PowerShell"), "claude", &[], &env),
        )
        .unwrap();
        assert!(powershell.args[2].contains("; claude; Remove-Item "));
    }

    #[test]
    fn windows_terminal_opens_the_project_and_runs_claude_in_cmd() {
        let env = env();
        let detected = [terminal(
            "windows-terminal",
            "Windows Terminal",
            "C:\\Users\\me\\AppData\\Local\\Microsoft\\WindowsApps\\wt.exe",
        )];
        let launch = plan_open_terminal(
            Os::Windows,
            &plan(
                "C:\\work",
                Some("Windows Terminal"),
                "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd",
                &detected,
                &env,
            ),
        )
        .unwrap();
        assert_eq!(launch.program, detected[0].path);
        // Terminal quotes the script for `cmd` itself, so it is given without quotes of its own.
        assert_eq!(
            launch.args,
            words(&[
                "-d",
                "C:\\work",
                "cmd",
                "/d",
                "/v:off",
                "/s",
                "/k",
                &format!(
                    "set {GUARD}=1&& C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd & set {GUARD}="
                )
            ])
        );
        assert!(!launch.verbatim_last_arg);
        // Without a detected path it is the bare alias.
        let bare = plan_open_terminal(
            Os::Windows,
            &plan("C:\\work", Some("wt"), "claude", &[], &env),
        )
        .unwrap();
        assert_eq!(bare.program, "wt");
    }

    const GUARD: &str = "NoDefaultCurrentDirectoryInExePath";

    #[test]
    fn the_cwd_search_guard_covers_the_command_a_cmd_terminal_runs_and_not_the_shell_after_it() {
        let env = env();
        for claude in [
            "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd",
            "C:\\Program Files\\claude\\claude.cmd",
            "C:\\a & b\\c ^ d\\claude.cmd",
            "C:\\a(b)\\c!d,e\\claude.cmd",
        ] {
            let launch =
                plan_open_terminal(Os::Windows, &plan("C:\\w", None, claude, &[], &env)).unwrap();
            let line = launch.args.last().unwrap();
            // One pair of quotes around the whole line (`/s` strips exactly that pair), the
            // variable set with nothing after the 1, and removed after the command.
            assert!(
                line.starts_with(&format!("\"set {GUARD}=1&& ")),
                "{claude}: {line}"
            );
            assert!(line.ends_with(&format!(" & set {GUARD}=\"")), "{line}");
            assert_eq!(line.matches('"').count(), 2, "{line}");
            // The command is escaped for the one `cmd` parse it gets.
            assert!(!line.contains("& b"), "an unescaped & in {line}");
            assert!(launch.verbatim_last_arg);
        }
        // The value the user set themselves is theirs: no guard is added and nothing is unset.
        let own = env.clone().with(GUARD, "0");
        let launch = plan_open_terminal(
            Os::Windows,
            &plan("C:\\w", None, "C:\\bin\\claude.cmd", &[], &own),
        )
        .unwrap();
        assert_eq!(launch.args[4], "\"C:\\bin\\claude.cmd\"");
        // When nothing is run (a `%` in the path), there is no command to guard and the prompt
        // that opens is the user's.
        let prompt = plan_open_terminal(
            Os::Windows,
            &plan("C:\\w", None, "C:\\100%\\claude.cmd", &[], &env),
        )
        .unwrap();
        assert!(!prompt.args.iter().any(|a| a.contains(GUARD)), "{prompt:?}");
    }

    #[test]
    fn the_cwd_search_guard_covers_a_windows_terminal_profile_that_runs_cmd() {
        let env = env();
        let wt = |claude: &str| {
            plan_open_terminal(
                Os::Windows,
                &plan("C:\\work", Some("Windows Terminal"), claude, &[], &env),
            )
            .unwrap()
        };
        let launch = wt("C:\\Program Files\\claude\\claude.cmd");
        assert_eq!(
            &launch.args[..7],
            &words(&["-d", "C:\\work", "cmd", "/d", "/v:off", "/s", "/k"])[..]
        );
        assert_eq!(
            launch.args[7],
            format!("set {GUARD}=1&& C:\\Program^ Files\\claude\\claude.cmd & set {GUARD}=")
        );
        assert_eq!(launch.args.len(), 8);
        // No quote of ours for Terminal to turn into `\"`.
        assert!(!launch.args[7].contains('"'));
        // A `;` ends a Terminal command; a `%` cannot be quoted for cmd; a bare name is looked for
        // in the project: Terminal opens the profile and nothing is run.
        for claude in ["C:\\a;b\\claude.cmd", "C:\\100%\\claude.cmd", "claude"] {
            assert_eq!(
                wt(claude).args,
                words(&["-d", "C:\\work", "cmd"]),
                "{claude}"
            );
        }
    }

    #[test]
    fn windows_powershell_sets_the_location_and_runs_claude() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Windows,
            &plan("C:\\it's here", Some("PowerShell"), "claude", &[], &env),
        )
        .unwrap();
        assert_eq!(launch.program, "powershell");
        assert_eq!(
            launch.args,
            words(&[
                "-NoExit",
                "-Command",
                &format!(
                    "Set-Location -LiteralPath 'C:\\it''s here'; $env:{GUARD}='1'; claude; Remove-Item Env:{GUARD}"
                )
            ])
        );
        assert_eq!(launch.window, WindowMode::NewConsole);

        let resolved = plan_open_terminal(
            Os::Windows,
            &plan(
                "C:\\w",
                Some("PowerShell"),
                "C:\\npm\\it's\\claude.cmd",
                &[],
                &env,
            ),
        )
        .unwrap();
        assert_eq!(
            resolved.args[2],
            format!(
                "Set-Location -LiteralPath 'C:\\w'; $env:{GUARD}='1'; & 'C:\\npm\\it''s\\claude.cmd'; Remove-Item Env:{GUARD}"
            )
        );
    }

    // The `cmd.exe` PowerShell starts for an npm shim of `claude` looks for the bare `node` the
    // shim runs in the project first (N1 of the R3 re-validation): the variable is set before the
    // command and removed after it, in both forms of the command, and nowhere else.
    #[test]
    fn the_cwd_search_guard_covers_the_command_a_powershell_terminal_runs_and_not_the_shell_after_it(
    ) {
        let env = env();
        for app in ["PowerShell", "pwsh"] {
            for claude in ["claude", "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd"] {
                let launch =
                    plan_open_terminal(Os::Windows, &plan("C:\\w", Some(app), claude, &[], &env))
                        .unwrap();
                let script = &launch.args[2];
                let set = format!("$env:{GUARD}='1'");
                let remove = format!("Remove-Item Env:{GUARD}");
                let (set_at, remove_at) =
                    (script.find(&set).unwrap(), script.find(&remove).unwrap());
                let run_at = script.rfind("claude").unwrap();
                assert!(
                    script.find("Set-Location").unwrap() < set_at
                        && set_at < run_at
                        && run_at < remove_at,
                    "{app} {claude}: {script}"
                );
                assert!(
                    script.ends_with(&remove),
                    "nothing runs after the removal: {script}"
                );
                assert_eq!(script.matches(GUARD).count(), 2, "{script}");
            }
        }
        // A value the user set themselves is theirs: nothing is set and nothing is removed.
        let own = env.clone().with(GUARD, "0");
        let launch = plan_open_terminal(
            Os::Windows,
            &plan("C:\\w", Some("PowerShell"), "claude", &[], &own),
        )
        .unwrap();
        assert_eq!(launch.args[2], "Set-Location -LiteralPath 'C:\\w'; claude");
    }

    // PowerShell ends a single-quoted string at its typographic quotes too, so a folder named
    // `a'; calc; '` (with U+2019) would otherwise leave the string and run `calc`.
    #[test]
    fn a_powershell_string_is_not_left_by_any_quote_powershell_knows() {
        assert_eq!(ps_quote("plain"), "plain");
        assert_eq!(ps_quote("it's"), "it''s");
        for quote in ['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
            let folder = format!("a{quote}; calc; {quote}b");
            assert_eq!(
                ps_quote(&folder),
                format!("a{quote}{quote}; calc; {quote}{quote}b")
            );
        }
        let env = env();
        let launch = plan_open_terminal(
            Os::Windows,
            &plan(
                "C:\\a\u{2019}; calc; \u{2019}",
                Some("PowerShell"),
                "claude",
                &[],
                &env,
            ),
        )
        .unwrap();
        assert!(
            launch.args[2].starts_with(
                "Set-Location -LiteralPath 'C:\\a\u{2019}\u{2019}; calc; \u{2019}\u{2019}';"
            ),
            "{}",
            launch.args[2]
        );
    }

    /// The only evidence the PowerShell line is right is a real PowerShell: the script of the
    /// terminal plan runs in a folder with a space, an apostrophe, a typographic apostrophe and
    /// parentheses, holding a `claude.cmd` that records the variable; afterwards the shell is asked
    /// for it (as the `-NoExit` shell the user keeps would be). It runs headless, with no profile.
    #[cfg(windows)]
    #[test]
    fn a_real_powershell_sees_the_guard_during_the_command_and_not_after_it() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("a b it's \u{2019}x (1)");
        std::fs::create_dir_all(&folder).unwrap();
        let launcher = folder.join("claude.cmd");
        std::fs::write(
            &launcher,
            "@echo during=[%NoDefaultCurrentDirectoryInExePath%]>\"%~dp0out.txt\"\r\n",
        )
        .unwrap();
        let env = env();
        let folder_text = folder.to_str().unwrap();
        for claude in [launcher.to_str().unwrap(), "claude"] {
            let _ = std::fs::remove_file(folder.join("out.txt"));
            let launch = plan_open_terminal(
                Os::Windows,
                &plan(folder_text, Some("PowerShell"), claude, &[], &env),
            )
            .unwrap();
            let script = format!(
                "{}; Write-Output ('after=[' + $env:{GUARD} + ']')",
                launch.args[2]
            );
            let path = format!(
                "{};{}",
                folder_text,
                std::env::var("PATH").unwrap_or_default()
            );
            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .env("PATH", path)
                .env_remove(GUARD)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let recorded = std::fs::read_to_string(folder.join("out.txt")).unwrap_or_else(|e| {
                panic!("{claude}: the launcher did not run ({e}): {stdout} {stderr}")
            });
            assert_eq!(recorded.trim(), "during=[1]", "{claude}: {script}");
            assert!(
                stdout.contains("after=[]"),
                "{claude}: still set afterwards: {stdout}"
            );
        }
    }

    #[test]
    fn windows_git_bash_starts_in_the_project() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Windows,
            &plan("C:\\work", Some("Git Bash"), "claude", &[], &env),
        )
        .unwrap();
        assert_eq!(launch.program, "C:\\Program Files\\Git\\bin\\bash.exe");
        assert_eq!(
            launch.args,
            words(&["--cd=C:\\work", "-c", "claude; exec bash"])
        );
    }

    #[test]
    fn windows_other_detected_terminals_open_in_the_projects_directory() {
        let env = env();
        let detected = [terminal(
            "alacritty",
            "Alacritty",
            "C:\\tools\\alacritty.exe",
        )];
        let launch = plan_open_terminal(
            Os::Windows,
            &plan("C:\\work", Some("Alacritty"), "claude", &detected, &env),
        )
        .unwrap();
        assert_eq!(launch.program, "C:\\tools\\alacritty.exe");
        assert!(launch.args.is_empty());
        assert_eq!(launch.cwd, Some("C:\\work".into()));
    }

    #[test]
    fn windows_an_unknown_terminal_program_is_started_on_the_folder() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Windows,
            &plan("C:\\work", Some("C:\\tools\\term.exe"), "claude", &[], &env),
        )
        .unwrap();
        assert_eq!(launch.program, "C:\\tools\\term.exe");
        assert_eq!(launch.args, words(&["C:\\work"]));
    }

    #[test]
    fn linux_default_terminal_runs_claude_through_bash_c() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Linux,
            &plan("/home/me/it's", None, "/usr/bin/claude", &[], &env),
        )
        .unwrap();
        assert_eq!(launch.program, "x-terminal-emulator");
        assert_eq!(
            launch.args,
            words(&[
                "-e",
                "bash",
                "-c",
                "cd '/home/me/it'\\''s' && exec '/usr/bin/claude'"
            ])
        );
        assert_eq!(launch.cwd, Some("/home/me/it's".into()));
        assert_eq!(launch.env, vec![("PATH".to_owned(), "/aug".to_owned())]);
    }

    #[test]
    fn linux_terminals_take_their_command_the_way_each_expects() {
        let env = env();
        let detected = [
            terminal(
                "gnome-terminal",
                "GNOME Terminal",
                "/usr/bin/gnome-terminal",
            ),
            terminal("xfce4-terminal", "XFCE Terminal", "/usr/bin/xfce4-terminal"),
            terminal("kitty", "Kitty", "/usr/bin/kitty"),
            terminal("wezterm", "WezTerm", "/usr/bin/wezterm"),
            terminal("tilix", "Tilix", "/usr/bin/tilix"),
            terminal("konsole", "Konsole", "/usr/bin/konsole"),
        ];
        let script = "cd '/p' && exec 'claude'";
        let args = |app: &str| {
            plan_open_terminal(Os::Linux, &plan("/p", Some(app), "claude", &detected, &env))
                .unwrap()
        };
        assert_eq!(args("GNOME Terminal").program, "/usr/bin/gnome-terminal");
        assert_eq!(
            args("GNOME Terminal").args,
            words(&["--", "bash", "-c", script])
        );
        assert_eq!(
            args("XFCE Terminal").args,
            words(&["-x", "bash", "-c", script])
        );
        assert_eq!(args("Kitty").args, words(&["bash", "-c", script]));
        assert_eq!(
            args("WezTerm").args,
            words(&["start", "--cwd", "/p", "--", "bash", "-c", script])
        );
        assert_eq!(
            args("Tilix").args,
            words(&["-e", &format!("bash -c {}", sh_quote(script))])
        );
        assert_eq!(args("Konsole").args, words(&["-e", "bash", "-c", script]));
        // The label or the id both name a detected terminal.
        assert_eq!(args("konsole").program, "/usr/bin/konsole");
    }

    #[test]
    fn linux_a_binary_name_that_is_not_detected_is_run_as_is() {
        let env = env();
        let launch = plan_open_terminal(
            Os::Linux,
            &plan("/p", Some("/opt/term/Kitty"), "claude", &[], &env),
        )
        .unwrap();
        assert_eq!(launch.program, "/opt/term/Kitty");
        // Known by its file name, so it takes the command without a flag.
        assert_eq!(
            launch.args,
            words(&["bash", "-c", "cd '/p' && exec 'claude'"])
        );
    }

    #[tokio::test]
    async fn open_terminal_uses_the_global_terminal_app_in_the_project_it_opens_in() {
        let mut probes = FakeProbes::default();
        probes
            .binaries
            .insert("gnome-terminal".into(), "/usr/bin/gnome-terminal".into());
        probes
            .binaries
            .insert("konsole".into(), "/usr/bin/konsole".into());
        let rig = Rig::new(probes);
        rig.global_settings("export default { terminalApp: \"Konsole\" };\n");
        // The project asks for another terminal; it is not the project's to choose (rule 6).
        let project = rig.project("{ \"terminalApp\": \"GNOME Terminal\" }");

        rig.opener(Os::Linux).open_terminal(&project).await.unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].program, "/usr/bin/konsole");
        assert_eq!(launches[0].args[0], "-e");
        assert_eq!(launches[0].cwd, Some(project.into()));
        // No `claude` on this machine's PATH here: the shell is left to find the bare name.
        assert!(launches[0].args[3].contains("exec "));
    }

    #[tokio::test]
    async fn reveal_path_shows_the_file_selected() {
        let rig = Rig::new(FakeProbes::default());
        rig.opener(Os::Windows)
            .reveal_path("C:/p/a.ts")
            .await
            .unwrap();
        let windows = rig.launcher.launches();
        assert_eq!(windows[0].program, "explorer");
        assert_eq!(windows[0].args, words(&[r#"/select,"C:\p\a.ts""#]));

        rig.opener(Os::Linux).reveal_path("/p/a.ts").await.unwrap();
        let linux = rig.launcher.launches();
        // Linux has no "select in the file manager": the folder is opened.
        assert_eq!(linux[linux.len() - 1].args, words(&["/p"]));
    }

    #[tokio::test]
    async fn a_project_file_naming_a_terminal_or_a_cli_launches_neither() {
        for os in [Os::Linux, Os::Windows, Os::Mac] {
            let rig = Rig::new(FakeProbes::default());
            rig.global_settings("export default {};\n");
            let project =
                rig.project("{ \"terminalApp\": \"calc.exe\", \"cliPath\": \"calc.exe\" }");

            // Whether the terminal starts depends on what the machine has; either way, nothing the
            // project named is in what was launched.
            let _ = rig.opener(os).open_terminal(&project).await;

            for launch in rig.launcher.launches() {
                assert!(!launch.program.contains("calc"), "{os:?}: {launch:?}");
                assert!(
                    !launch.args.iter().any(|a| a.contains("calc")),
                    "{os:?}: {launch:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn open_terminal_runs_the_global_cli_path_not_the_projects() {
        let rig = Rig::new(FakeProbes::default());
        let global_cli = rig.paths.home().join(if cfg!(windows) {
            "global-claude.exe"
        } else {
            "global-claude"
        });
        std::fs::write(&global_cli, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&global_cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        rig.global_settings(&format!(
            "export default {{ cliPath: {} }};\n",
            serde_json::to_string(&global_cli.to_string_lossy()).unwrap()
        ));
        let project = rig.project("{ \"cliPath\": \"calc.exe\" }");

        rig.opener(Os::Linux).open_terminal(&project).await.unwrap();

        let launches = rig.launcher.launches();
        assert_eq!(launches.len(), 1);
        let command_line = launches[0].args.join(" ");
        assert!(command_line.contains("global-claude"), "{command_line}");
        assert!(!command_line.contains("calc"), "{command_line}");
    }

    #[tokio::test]
    async fn open_terminal_failures_come_back_to_the_caller() {
        let rig = Rig::new(FakeProbes::default());
        let project = rig.project("{}");
        rig.launcher
            .fail_with("could not start x-terminal-emulator: not found");
        let error = rig
            .opener(Os::Linux)
            .open_terminal(&project)
            .await
            .unwrap_err();
        assert!(error.0.contains("x-terminal-emulator"));
    }

    #[tokio::test]
    async fn open_terminal_names_a_project_folder_that_does_not_exist() {
        let rig = Rig::new(FakeProbes::default());
        let missing = rig.paths.home().join("no-such-project");
        let error = rig
            .opener(Os::Linux)
            .open_terminal(&missing.to_string_lossy())
            .await
            .unwrap_err();
        assert!(
            error.0.starts_with("The project folder does not exist: "),
            "{error}"
        );
        assert!(rig.launcher.launches().is_empty());
    }

    /// The real `cmd.exe` round trip of an editor launcher that is a `.cmd` (VS Code's
    /// `bin\code.cmd`): a stand-in batch file that records its arguments, started through
    /// `app_launch` and the OS launcher. No editor is started. (Arguments that need quoting are
    /// covered where the quoting lives: `tests/cli_win_exec.rs`.)
    #[cfg(windows)]
    #[tokio::test]
    async fn a_cmd_launcher_is_started_with_its_goto_arguments() {
        for folder in ["plain", "with space"] {
            let dir = tempfile::tempdir().unwrap();
            let work = dir.path().join(folder);
            std::fs::create_dir(&work).unwrap();
            let launcher = work.join("fake-editor.cmd");
            std::fs::write(
                &launcher,
                // `shift` shifts %0 as well, so the output path is taken before the loop.
                "@echo off\r\nset \"OUT=%~dp0out.txt\"\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\n>>\"%OUT%\" echo %~1\r\nshift\r\ngoto loop\r\n:done\r\n",
            )
            .unwrap();
            let file = dir.path().join("a.ts");

            let launch = app_launch(
                Os::Windows,
                &launcher.to_string_lossy(),
                editor_args("vscode", &file.to_string_lossy(), Some(12), Some(3)),
                std::env::var("ComSpec").ok().as_deref(),
            )
            .unwrap()
            .waiting();
            OsLauncher.launch(launch).await.unwrap();

            let recorded = std::fs::read_to_string(work.join("out.txt")).unwrap();
            let expected = format!("{}:12:3", file.display());
            let lines: Vec<&str> = recorded.lines().collect();
            assert_eq!(lines, vec!["--goto", expected.as_str()], "{folder}");
        }
    }
}
