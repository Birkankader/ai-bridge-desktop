use super::ToolContext;
use std::path::{Component, Path, PathBuf};

fn canonical(path: &Path) -> Result<PathBuf, String> {
    // One spelling for a canonical path on every side of a comparison: the verbatim
    // `\\?\` prefix is stripped, including the UNC form (`\\?\UNC\server\share`).
    let canonical = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    Ok(crate::native::sandbox::plain_canonical(canonical))
}

fn unsafe_component(value: &str) -> bool {
    if value.is_empty() || value == "." {
        return false;
    }
    if value == ".." || value.ends_with(['.', ' ']) || value.contains([':', '\0']) {
        return true;
    }
    let base = value.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

pub(crate) fn validate_input(input: &str) -> Result<(), String> {
    if input.len() > 32760 || input.contains('\0') {
        return Err("Invalid path".into());
    }
    let normalized = input.replace('\\', "/");
    if normalized.starts_with("//")
        || normalized.starts_with("/??/")
        || normalized.starts_with("//?/")
    {
        return Err("Device and network paths are not supported".into());
    }
    for (i, part) in normalized.split('/').enumerate() {
        // An absolute drive prefix is accepted only on Windows. Every other colon is an ADS.
        if cfg!(windows)
            && i == 0
            && part.len() == 2
            && part.as_bytes()[0].is_ascii_alphabetic()
            && part.ends_with(':')
            && normalized.as_bytes().get(2) == Some(&b'/')
        {
            continue;
        }
        if unsafe_component(part) {
            return Err("Traversal, device names, streams and aliased paths are forbidden".into());
        }
    }
    Ok(())
}

/// Whether a path names Git metadata: a `.git` part, in any case. Asked of a path that has been
/// resolved, so a Windows short name (`GIT~1`) of an existing `.git` is caught as its long name.
pub(crate) fn is_git_metadata(path: &Path) -> bool {
    path.components().any(|part| {
        part.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
    })
}

/// Refuses a write into the app's own data folder reached through a workspace that holds it, such
/// as a home folder opened as a project, or the data folder itself opened as one: the folder holds
/// the user's grants (hooks, MCP servers, plugins, rules), and a grant the agent could write would be
/// no grant. A root the app made inside it, a child task's or a merge's worktree
/// (`native-worktrees/<id>/tree`), is that task's own and stays writable; nothing else in the folder
/// is, whatever root holds it. Asked of a resolved path.
pub(crate) fn reject_app_data(
    data_dir: Option<&Path>,
    roots: &[PathBuf],
    path: &Path,
) -> Result<(), String> {
    let Some(data_dir) = data_dir else {
        return Ok(());
    };
    // A folder that does not exist yet holds nothing to protect, and nothing under it resolves.
    let Ok(data_dir) = canonical(data_dir) else {
        return Ok(());
    };
    if !path.starts_with(&data_dir)
        || roots
            .iter()
            .any(|root| is_task_tree(&data_dir, root) && path.starts_with(root))
    {
        return Ok(());
    }
    Err(format!(
        "The path is inside AI Bridge's data folder ({}), which holds the user's own grants for hooks, MCP servers and plugins. File tools never write there; the user changes these in Settings.",
        data_dir.display()
    ))
}

/// Whether a root is a worktree the app made for a task inside its data folder, or a folder in one:
/// `native-worktrees/<id>/tree`, as `Worktrees` lays them out. The data folder itself, the packages
/// folder and a package (with its owner and baseline records) are not.
fn is_task_tree(data_dir: &Path, root: &Path) -> bool {
    let Ok(inside) = root.strip_prefix(data_dir) else {
        return false;
    };
    let parts = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    parts.len() >= 3 && parts[0] == "native-worktrees" && parts[2] == "tree"
}

/// The app's own files that hold a credential, a sign-in or the key that signs the user's grants,
/// by the name before the first dot, so a `.bad` copy or a temporary file of a save counts too:
/// provider keys and sign-ins, MCP sign-ins, web search keys, the grant key, the paired devices, the
/// Jira and Bitbucket connections and the Claude accounts and launcher secret older releases left.
/// See `is_app_secret_file`.
const APP_SECRET_FILES: [&str; 9] = [
    "native-provider",
    "native-provider-oauth",
    "native-mcp-oauth",
    "native-web-search",
    "grant-key",
    "remote-access",
    "atlassian",
    "accounts",
    "auth-secret",
];
/// The app's data folder, and the one releases up to 0.39 used, which the legacy import copies from.
const APP_DATA_FOLDERS: [&str; 2] = [".ai-bridge", ".claude-code-for-acme"];

/// Whether this is one of AI Bridge's own credential files in its data folder, reached through a
/// workspace that holds the folder (a home folder opened as a project). No file tool returns its
/// bytes: not `read_file`, with or without an approval, and not a search or a diff. The user manages
/// these in Settings. Told by the folder's name and the file's, so it holds in a test or a console
/// run whatever the data folder of the process is; compared without case, as Windows compares.
pub(crate) fn is_app_secret_file(path: &Path) -> bool {
    let is_data_folder = |folder: Option<&Path>| {
        folder.and_then(Path::file_name).is_some_and(|name| {
            let name = name.to_string_lossy();
            APP_DATA_FOLDERS
                .iter()
                .any(|folder| name.eq_ignore_ascii_case(folder))
        })
    };
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_ascii_lowercase();
    let parent = path.parent();
    if is_data_folder(parent) {
        let stem = name.split('.').next().unwrap_or("");
        return APP_SECRET_FILES.contains(&stem);
    }
    // `accounts/<id>.json`: a saved Claude login of a plugin-era release. `browser-tabs/<code>`:
    // the authentication keys of the browser extension's native messaging host.
    parent.is_some_and(|folder| {
        folder.file_name().is_some_and(|name| {
            let name = name.to_string_lossy();
            name.eq_ignore_ascii_case("accounts") || name.eq_ignore_ascii_case("browser-tabs")
        }) && is_data_folder(folder.parent())
    })
}

pub(crate) fn reject_git_metadata(input: &str) -> Result<(), String> {
    if input
        .replace('\\', "/")
        .split('/')
        .any(|part| part.eq_ignore_ascii_case(".git"))
    {
        return Err("Git metadata is outside isolated child file authority".into());
    }
    Ok(())
}

pub(crate) fn reject_link(path: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err("Symbolic links are not traversed".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("Reparse points are not traversed".into());
        }
    }
    Ok(())
}

pub(super) fn roots(context: &ToolContext) -> Result<Vec<PathBuf>, String> {
    canonical_roots(&context.roots)
}

/// Whether this file's name says it holds secrets: `read_file` asks before returning its bytes and
/// `search_files` does not open it. A fixed list on the final name, and for two tool logins also on
/// the folder: `config.json` in `.docker`, `config` in `.kube`. Compared without case because
/// Windows compares that way, and read from the resolved path so a short name cannot slip past.
/// AI Bridge's own credential files count too (`is_app_secret_file`); `read_file` refuses those
/// outright instead of asking.
pub(crate) fn is_secret_file(path: &Path) -> bool {
    if is_app_secret_file(path) {
        return true;
    }
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_ascii_lowercase();
    if name == ".env" || name.starts_with(".env.") {
        return !name.ends_with(".example") && !name.ends_with(".sample");
    }
    if name.ends_with(".pem")
        || name.ends_with(".key")
        || name.ends_with(".pfx")
        || name.ends_with(".p12")
        || matches!(
            name.as_str(),
            "id_rsa" | "id_ed25519" | ".npmrc" | ".netrc" | ".git-credentials" | ".pypirc"
        )
        || credentials_file(name.strip_prefix('.').unwrap_or(&name))
    {
        return true;
    }
    // A tool's own login: Docker's `config.json` and Kubernetes' `config` beside their folders.
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .map(|folder| folder.to_string_lossy().to_ascii_lowercase());
    matches!(
        (name.as_str(), folder.as_deref()),
        ("config.json", Some(".docker")) | ("config", Some(".kube"))
    )
}
/// `credentials.json`, `credentials` and Claude Code's `.credentials.json` (the caller strips one
/// leading dot), but not source code that only handles credentials.
fn credentials_file(name: &str) -> bool {
    name.starts_with("credentials") && !is_source_file(name)
}
/// `credentials.rs` is code that handles credentials, not one: asking for it on every read would stop
/// an unattended chat over a file it may freely change.
fn is_source_file(name: &str) -> bool {
    const SOURCE: [&str; 21] = [
        "rs", "ts", "tsx", "js", "jsx", "mjs", "py", "go", "java", "kt", "cs", "c", "h", "cpp",
        "hpp", "rb", "php", "swift", "md", "sh", "html",
    ];
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| SOURCE.contains(&extension))
}

const MAX_SUGGESTIONS: usize = 3;
const MAX_SUGGESTION_ENTRIES: usize = 10000;

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, left) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let cost = diagonal + usize::from(left != *right);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    row[b.len()]
}

/// How near an existing name is to the one asked for. Lower is nearer, `None` is not near at all.
fn name_distance(name: &str, wanted: &str) -> Option<usize> {
    let (name, wanted) = (name.to_lowercase(), wanted.to_lowercase());
    if name.contains(&wanted) || wanted.contains(&name) {
        return Some(name.len().abs_diff(wanted.len()).min(2));
    }
    let distance = edit_distance(&name, &wanted);
    (distance <= (wanted.chars().count() / 3).max(1)).then_some(distance)
}

/// The text for a path that does not exist, or `None` when the path is wrong some other way: the
/// nearest names beside it, and files of the same name elsewhere under its root. It only looks
/// inside a workspace root, never through a link and never at `.git`, and it lists names the
/// `list_files` tool would list anyway.
pub(crate) fn missing_hint(roots: &[PathBuf], input: &str) -> Option<String> {
    validate_input(input).ok()?;
    let relative_input = PathBuf::from(input);
    if relative_input
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let candidate = if relative_input.is_absolute() {
        relative_input
    } else {
        roots.first()?.join(relative_input)
    };
    let root = roots.iter().find(|root| candidate.starts_with(root))?;
    if std::fs::symlink_metadata(&candidate).err()?.kind() != std::io::ErrorKind::NotFound {
        return None;
    }
    let relative = candidate.strip_prefix(root).ok()?;
    let mut folder = root.clone();
    let mut wanted = None;
    for part in relative.components() {
        let next = folder.join(part.as_os_str());
        if next.is_dir() && reject_link(&next).is_ok() {
            folder = next;
        } else {
            wanted = Some(part.as_os_str().to_string_lossy().into_owned());
            break;
        }
    }
    let wanted = wanted?;
    let mut near = std::fs::read_dir(&folder)
        .ok()?
        .flatten()
        .take(MAX_SUGGESTION_ENTRIES)
        .filter(|entry| reject_link(&entry.path()).is_ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case(".git") {
                return None;
            }
            Some((name_distance(&name, &wanted)?, entry.path()))
        })
        .collect::<Vec<_>>();
    near.sort();
    let mut found: Vec<PathBuf> = near
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, path)| path)
        .collect();
    if found.len() < MAX_SUGGESTIONS {
        // The right file in the wrong folder is the other common mistake.
        let base = candidate.file_name()?.to_string_lossy().to_lowercase();
        let walker = ignore::WalkBuilder::new(root)
            .hidden(false)
            .follow_links(false)
            .require_git(false)
            .threads(1)
            .filter_entry(|entry| {
                !entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(".git")
                    && reject_link(entry.path()).is_ok()
            })
            .build();
        for entry in walker.take(MAX_SUGGESTION_ENTRIES).flatten() {
            if found.len() == MAX_SUGGESTIONS {
                break;
            }
            let same = entry.file_name().to_string_lossy().to_lowercase() == base;
            if same && !found.iter().any(|path| path == entry.path()) {
                found.push(entry.into_path());
            }
        }
    }
    let shown = found
        .iter()
        .map(|path| format!("- {}", path.display()))
        .collect::<Vec<_>>()
        .join("\n");
    Some(if found.is_empty() {
        format!(
            "Path not found: {input}. The nearest folder that exists is {}; use list_files to see what is there.",
            folder.display()
        )
    } else {
        format!("Path not found: {input}. Did you mean one of these?\n{shown}")
    })
}

/// Records every ancestor directory between a touched path and its workspace root. Best-effort:
/// recording never makes a tool call fail, and paths outside the roots are ignored.
pub(crate) fn record_touched(context: &ToolContext, roots: &[PathBuf], path: &Path) {
    let Some(root) = roots.iter().find(|root| path.starts_with(root)) else {
        return;
    };
    let mut dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().unwrap_or(path).to_path_buf()
    };
    let mut touched = context
        .touched_dirs
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        if dir != *root {
            touched.insert(dir.clone());
        }
        if dir == *root {
            break;
        }
        match dir.parent() {
            Some(parent) if parent.starts_with(root) => dir = parent.to_path_buf(),
            _ => break,
        }
    }
}
pub(crate) fn canonical_roots(roots: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if roots.is_empty() {
        return Err("No workspace roots configured".into());
    }
    roots
        .iter()
        .map(|root| {
            reject_link(root)?;
            let root = canonical(root)?;
            if !root.is_dir() {
                return Err("Workspace root must be a directory".into());
            }
            Ok(root)
        })
        .collect()
}

pub(crate) fn resolve(roots: &[PathBuf], input: &str, allow_new: bool) -> Result<PathBuf, String> {
    validate_input(input)?;
    let input = PathBuf::from(input);
    if input
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("Parent traversal is forbidden".into());
    }
    let candidate = if input.is_absolute() {
        input
    } else {
        roots[0].join(input)
    };
    let root = roots
        .iter()
        .find(|root| candidate.starts_with(root))
        .ok_or("Path is outside the workspace")?;
    reject_link(root)?;
    let relative = candidate.strip_prefix(root).map_err(|e| e.to_string())?;
    let mut current = root.clone();
    let components: Vec<_> = relative.components().collect();
    for (i, part) in components.iter().enumerate() {
        current.push(part.as_os_str());
        match std::fs::symlink_metadata(&current) {
            Ok(_) => reject_link(&current)?,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && allow_new
                    && i + 1 == components.len() => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let existing = if current.exists() {
        current.as_path()
    } else {
        current.parent().ok_or("Missing parent")?
    };
    let canonical = canonical(existing)?;
    if !canonical.starts_with(root) {
        return Err("Resolved path escapes workspace".into());
    }
    // Canonicalize parent too: root-relative spelling remains stable, even on Windows where
    // canonicalize returns a verbatim prefix. Never feed that prefix back through model input.
    if current.exists() {
        Ok(canonical)
    } else {
        Ok(canonical.join(current.file_name().ok_or("Missing filename")?))
    }
}

pub(crate) fn revalidate(
    roots: &[PathBuf],
    path: &Path,
    allow_new: bool,
) -> Result<PathBuf, String> {
    let root = roots
        .iter()
        .find(|root| path.starts_with(root))
        .ok_or("Path is outside workspace")?;
    let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
    // Internal canonical paths can have a Windows verbatim prefix; only their relative part
    // crosses input validation, never the system-produced prefix.
    resolve(&[root.clone()], &relative.to_string_lossy(), allow_new)
}
