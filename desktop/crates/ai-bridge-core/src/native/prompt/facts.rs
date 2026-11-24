//! What the prompt says about the workspace roots beyond their paths: the Git branch each one is on,
//! read from the repository's `HEAD` file without running Git, and the build files at each root, so
//! a model knows the project's tools before its first command.
//!
//! The branch can change during a turn (`git_switch`, a command), so it goes into the line rebuilt
//! for every request, behind the history. The build files go into the environment block, which a
//! chat keeps until its next summary; a build file added later reaches the model as a changed
//! instruction. Both read only small files at the roots and never fail a request: what cannot be
//! read is left out.
use serde_json::Value;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

/// A file's text when it is at most `limit` bytes; `None` for anything else.
fn read_small(path: &Path, limit: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    let mut text = String::new();
    file.take(limit).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The Git directory of the repository a folder is in: the nearest `.git` folder above it, or the
/// one a worktree's `.git` file points to.
fn git_dir(root: &Path) -> Option<PathBuf> {
    for dir in root.ancestors() {
        let dot = dir.join(".git");
        let Ok(meta) = std::fs::symlink_metadata(&dot) else {
            continue;
        };
        if meta.is_dir() {
            return Some(dot);
        }
        let text = read_small(&dot, 4096)?;
        let target = Path::new(text.trim().strip_prefix("gitdir:")?.trim());
        return Some(if target.is_absolute() {
            target.to_path_buf()
        } else {
            dir.join(target)
        });
    }
    None
}

/// Where a root's repository stands: `on branch main`, or `detached HEAD at 1a2b3c4`; `None` outside
/// a repository or for a `HEAD` this cannot read.
pub fn head(root: &Path) -> Option<String> {
    let text = read_small(&git_dir(root)?.join("HEAD"), 4096)?;
    let text = text.trim();
    if let Some(reference) = text.strip_prefix("ref:") {
        let reference = reference.trim();
        let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference);
        let plain = !branch.is_empty()
            && branch.chars().count() <= 200
            && !branch.chars().any(|c| c.is_control() || c.is_whitespace());
        return plain.then(|| format!("on branch {branch}"));
    }
    (text.len() >= 7 && text.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("detached HEAD at {}", &text[..7]))
}

/// The Git line of the request: each root's branch, one line for one root. `None` when no root is
/// in a repository.
pub fn git_line(roots: &[PathBuf]) -> Option<String> {
    let heads = roots
        .iter()
        .filter_map(|root| Some((root, head(root)?)))
        .collect::<Vec<_>>();
    match heads.as_slice() {
        [] => None,
        [(_, head)] if roots.len() == 1 => Some(format!("Git: {head}")),
        _ => Some(format!(
            "Git:\n{}",
            heads
                .iter()
                .map(|(root, head)| format!("- {}: {head}", root.display()))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

/// Build files the prompt names, with the tool each one means.
const BUILD_FILES: &[(&str, &str)] = &[
    ("Cargo.toml", "cargo"),
    ("go.mod", "go"),
    ("pyproject.toml", "Python"),
    ("setup.py", "Python"),
    ("requirements.txt", "pip"),
    ("pom.xml", "Maven"),
    ("build.gradle", "Gradle"),
    ("build.gradle.kts", "Gradle"),
    ("CMakeLists.txt", "CMake"),
    ("Makefile", "make"),
    ("Gemfile", "bundler"),
    ("composer.json", "composer"),
    ("deno.json", "deno"),
];

/// The package manager a JavaScript project's lock file names.
fn package_manager(root: &Path) -> &'static str {
    [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("bun.lock", "bun"),
        ("package-lock.json", "npm"),
    ]
    .iter()
    .find(|(file, _)| root.join(file).is_file())
    .map_or("npm", |(_, manager)| manager)
}

/// `package.json` with its manager and the names of its scripts, at most 12; never their commands,
/// which are the project's text.
fn package_json(root: &Path) -> Option<String> {
    let path = root.join("package.json");
    if !path.is_file() {
        return None;
    }
    let manager = package_manager(root);
    let scripts = read_small(&path, 256 * 1024)
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|json| json["scripts"].as_object().cloned())
        .map(|scripts| {
            scripts
                .keys()
                .filter(|name| {
                    name.len() <= 40
                        && name
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || ":-_.".contains(c))
                })
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(if scripts.is_empty() {
        format!("package.json ({manager})")
    } else {
        format!("package.json ({manager}; scripts: {})", scripts.join(", "))
    })
}

/// What one root holds, such as `Cargo.toml (cargo), package.json (pnpm; scripts: build, test)`.
fn build_files(root: &Path) -> Vec<String> {
    let mut found = BUILD_FILES
        .iter()
        .filter(|(file, _)| root.join(file).is_file())
        .map(|(file, tool)| format!("{file} ({tool})"))
        .collect::<Vec<_>>();
    found.extend(package_json(root));
    for (wrapper, what) in [("gradlew", "Gradle wrapper"), ("mvnw", "Maven wrapper")] {
        if root.join(wrapper).is_file() {
            found.push(format!("{wrapper} ({what})"));
        }
    }
    // A .NET solution or project is named by its own file, so the folder is listed, briefly.
    let dotnet = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .take(500)
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".sln") || name.ends_with(".csproj"))
        .take(3)
        .collect::<Vec<_>>();
    if !dotnet.is_empty() {
        let mut names = dotnet;
        names.sort();
        found.push(format!("{} (dotnet)", names.join(", ")));
    }
    found
}

/// The environment block's line about build files, or `None` when no root has one.
pub fn build_line(roots: &[PathBuf]) -> Option<String> {
    let per_root = roots
        .iter()
        .map(|root| (root, build_files(root)))
        .filter(|(_, found)| !found.is_empty())
        .collect::<Vec<_>>();
    let note = "Where the project instructions name build or test commands, use theirs.";
    match per_root.as_slice() {
        [] => None,
        [(_, found)] if roots.len() == 1 => {
            Some(format!("- Build files: {}. {note}", found.join(", ")))
        }
        _ => Some(format!(
            "- Build files ({note}):\n{}",
            per_root
                .iter()
                .map(|(root, found)| format!("  - {}: {}", root.display(), found.join(", ")))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn the_branch_is_read_from_head_also_through_a_worktree_file() {
        let repo = folder();
        let git = repo.path().join(".git");
        std::fs::create_dir(&git).unwrap();
        std::fs::write(git.join("HEAD"), "ref: refs/heads/feature/KEY-1-fix\n").unwrap();
        let nested = repo.path().join("crates").join("core");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            head(&nested).as_deref(),
            Some("on branch feature/KEY-1-fix")
        );

        std::fs::write(
            git.join("HEAD"),
            "1a2b3c4d5e6f7a8b9c0d1a2b3c4d5e6f7a8b9c0d\n",
        )
        .unwrap();
        assert_eq!(
            head(repo.path()).as_deref(),
            Some("detached HEAD at 1a2b3c4")
        );

        let worktree = folder();
        let elsewhere = folder();
        std::fs::write(elsewhere.path().join("HEAD"), "ref: refs/heads/side\n").unwrap();
        std::fs::write(
            worktree.path().join(".git"),
            format!("gitdir: {}\n", elsewhere.path().display()),
        )
        .unwrap();
        assert_eq!(head(worktree.path()).as_deref(), Some("on branch side"));
    }

    #[test]
    fn a_head_that_is_not_a_plain_name_says_nothing() {
        let repo = folder();
        let git = repo.path().join(".git");
        std::fs::create_dir(&git).unwrap();
        std::fs::write(git.join("HEAD"), "ref: refs/heads/a\u{1b}[31mred\n").unwrap();
        assert_eq!(head(repo.path()), None);
        std::fs::write(git.join("HEAD"), "garbage").unwrap();
        assert_eq!(head(repo.path()), None);
        let outside = folder();
        assert_eq!(git_line(&[outside.path().to_path_buf()]), None);
    }

    #[test]
    fn the_git_line_names_each_root_when_there_are_several() {
        let one = folder();
        std::fs::create_dir(one.path().join(".git")).unwrap();
        std::fs::write(one.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(
            git_line(&[one.path().to_path_buf()]).as_deref(),
            Some("Git: on branch main")
        );
        let other = folder();
        let line = git_line(&[one.path().to_path_buf(), other.path().to_path_buf()]).unwrap();
        assert_eq!(
            line,
            format!("Git:\n- {}: on branch main", one.path().display())
        );
    }

    #[test]
    fn build_files_name_their_tool_and_a_package_its_manager_and_scripts() {
        let root = folder();
        std::fs::write(root.path().join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(
            root.path().join("package.json"),
            r#"{"scripts":{"build":"vite build","test":"vitest","bad name;rm":"x"}}"#,
        )
        .unwrap();
        std::fs::write(root.path().join("pnpm-lock.yaml"), "").unwrap();
        std::fs::write(root.path().join("App.sln"), "").unwrap();
        let line = build_line(&[root.path().to_path_buf()]).unwrap();
        assert_eq!(
            line,
            "- Build files: Cargo.toml (cargo), package.json (pnpm; scripts: build, test), App.sln (dotnet). Where the project instructions name build or test commands, use theirs."
        );
        assert!(
            !line.contains("vite build"),
            "a script's command is the project's text"
        );
    }

    #[test]
    fn a_root_without_build_files_adds_no_line() {
        let empty = folder();
        assert_eq!(build_line(&[empty.path().to_path_buf()]), None);
        let broken = folder();
        std::fs::write(broken.path().join("package.json"), "{ not json").unwrap();
        assert_eq!(
            build_line(&[broken.path().to_path_buf()]).as_deref(),
            Some("- Build files: package.json (npm). Where the project instructions name build or test commands, use theirs.")
        );
    }
}
