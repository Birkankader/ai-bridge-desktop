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
