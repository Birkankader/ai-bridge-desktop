//! Which memory a folder reads and writes: the identity of a project folder.
//!
//! A folder inside a Git work tree is known by its remote (host and path, never the address itself,
//! which can carry a user name) plus the folder's own path inside the repository, so a second clone
//! of the same repository finds the same memory and two folders of one monorepo keep theirs apart. A
//! folder with no remote is known by its path. A folder reads both identities, the remote's first,
//! so memory saved before a remote existed is still found; it writes to the first one.
//!
//! Nothing here starts a process: the remote is read from the repository's own `config` file.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// One folder of an environment, as memory knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// The identities this folder reads, the one it writes first.
    pub ids: Vec<String>,
    /// The folder's own name, for what the user reads.
    pub name: String,
    pub path: PathBuf,
}

impl Folder {
    pub fn write_id(&self) -> &str {
        &self.ids[0]
    }
}

fn digest(kind: &str, parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    for part in parts {
        hasher.update([0]);
        hasher.update(part.as_bytes());
    }
    hasher
        .finalize()
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A path as text that is the same however it was spelled: forward slashes, no trailing slash, no
/// `\\?\` prefix, and lower case on Windows, where the file system does not tell case apart.
pub fn normalized(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let text = text.trim_end_matches('/');
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

/// The work tree `path` is in and the directory that holds its `config`: a `.git` directory, or for a
/// linked work tree or a submodule the directory its `.git` file names (and from there the common
/// directory, where the remotes are).
fn repository(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut at = Some(path);
    while let Some(dir) = at {
        let dot_git = dir.join(".git");
        if let Ok(metadata) = std::fs::metadata(&dot_git) {
            if metadata.is_dir() {
                return Some((dir.to_path_buf(), dot_git));
            }
            if metadata.is_file() && metadata.len() < 4096 {
                let text = std::fs::read_to_string(&dot_git).ok()?;
                let named = text.trim().strip_prefix("gitdir:")?.trim();
                let git_dir = dir.join(named);
                let common = std::fs::read_to_string(git_dir.join("commondir"))
                    .ok()
                    .map(|common| git_dir.join(common.trim()))
                    .unwrap_or(git_dir);
                return Some((dir.to_path_buf(), common));
            }
        }
        at = dir.parent();
    }
    None
}

/// The address of `origin`, or of the first remote by name when there is no `origin`.
fn remote_address(config: &str) -> Option<String> {
    let mut remotes: Vec<(String, String)> = vec![];
    let mut section: Option<String> = None;
    for line in config.lines() {
        let line = line.trim();
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']').trim();
            section = header
                .strip_prefix("remote")
                .map(|name| name.trim().trim_matches('"').to_owned());
            continue;
        }
        let Some(name) = &section else { continue };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("url") && !value.trim().is_empty() {
            remotes.push((name.clone(), value.trim().to_owned()));
        }
    }
    remotes.sort();
    remotes
        .iter()
        .find(|(name, _)| name == "origin")
        .or_else(|| remotes.first())
        .map(|(_, address)| address.clone())
}

/// `host/path` of a remote address: no scheme, no user, no port, no `.git`, lower case. The `scm/`
/// in front of a Bitbucket Data Center HTTP path is left out, so the HTTP and the SSH address of one
/// repository are the same repository.
pub fn remote_key(address: &str) -> Option<String> {
    let address = address.trim();
    let (host, path) = if let Some((_, rest)) = address.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        // An IPv6 host keeps its brackets; anything after them, or after the last colon, is a port.
        let host = match host.strip_prefix('[').and_then(|h| h.split_once(']')) {
            Some((inside, _)) => inside,
            None => host.split(':').next()?,
        };
        (host, path)
    } else if let Some((user_host, path)) = address.split_once(':') {
        // `git@host:path`, the scp-like form. A drive letter is a local path, not a host.
        if user_host.len() < 2 || user_host.contains(['/', '\\']) {
            return None;
        }
        (user_host.rsplit('@').next()?, path)
    } else {
        return None;
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let path = path.strip_prefix("scm/").unwrap_or(path);
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(format!("{host}/{path}").to_lowercase())
}

/// The folder at `root`. Never fails: a folder that cannot be read as a repository is known by its
/// path.
pub fn of(root: &Path) -> Folder {
    let path_text = normalized(root);
    let path_id = digest("path", &[&path_text]);
    let name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path_text.clone());
    let remote_id = repository(root).and_then(|(tree, git_dir)| {
        let config = std::fs::read_to_string(git_dir.join("config")).ok()?;
        let key = remote_key(&remote_address(&config)?)?;
        let tree_text = normalized(&tree);
        let inside = path_text
            .strip_prefix(&tree_text)
            .unwrap_or("")
            .trim_matches('/')
            .to_owned();
        Some(digest("remote", &[&key, &inside]))
    });
    let mut ids = vec![];
    ids.extend(remote_id);
    ids.push(path_id);
    Folder {
        ids,
        name,
        path: root.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(dir: &Path, address: Option<&str>) {
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let remote = address
            .map(|address| format!("[remote \"origin\"]\n\turl = {address}\n"))
            .unwrap_or_default();
        std::fs::write(
            dir.join(".git").join("config"),
            format!("[core]\n\tbare = false\n{remote}"),
        )
        .unwrap();
    }

    #[test]
    fn the_same_repository_is_the_same_key_however_it_is_addressed() {
        let expected = Some("git.example.com/acme/acme-j".to_owned());
        for address in [
            "https://git.example.com/scm/ACME/acme-j.git",
            "https://someone:secret@git.example.com:8443/scm/acme/acme-j",
            "ssh://git@git.example.com:7999/ACME/acme-j.git",
            "git@git.example.com:ACME/acme-j.git",
        ] {
            assert_eq!(remote_key(address), expected, "{address}");
        }
        assert_eq!(remote_key("C:\\repos\\acme-j"), None);
        assert_eq!(remote_key("/srv/git/acme-j.git"), None);
    }

    #[test]
    fn two_clones_share_an_identity_and_another_repository_does_not() {
        let home = tempfile::tempdir().unwrap();
        let (first, second, other) = (
            home.path().join("a/acme-j"),
            home.path().join("b/acme-j-copy"),
            home.path().join("a/acme-w"),
        );
        repo(
            &first,
            Some("https://git.example.com/scm/acme/acme-j.git"),
        );
        repo(&second, Some("git@git.example.com:acme/acme-j.git"));
        repo(
            &other,
            Some("https://git.example.com/scm/acme/acme-w.git"),
        );
        let (first, second, other) = (of(&first), of(&second), of(&other));
        assert_eq!(first.ids.len(), 2);
        assert_eq!(first.write_id(), second.write_id());
        assert_ne!(first.ids[1], second.ids[1], "each clone keeps its own path");
        assert_ne!(first.write_id(), other.write_id());
        assert_eq!(first.name, "acme-j");
    }

    #[test]
    fn a_folder_inside_a_repository_has_its_own_identity() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path().join("mono");
        repo(&tree, Some("https://git.example.com/scm/team/mono.git"));
        std::fs::create_dir_all(tree.join("services/api")).unwrap();
        std::fs::create_dir_all(tree.join("services/web")).unwrap();
        let (root, api, web) = (
            of(&tree),
            of(&tree.join("services/api")),
            of(&tree.join("services/web")),
        );
        assert_ne!(root.write_id(), api.write_id());
        assert_ne!(api.write_id(), web.write_id());
        assert_eq!(api.ids.len(), 2);
    }

    #[test]
    fn a_folder_without_a_remote_is_known_by_its_path_and_keeps_that_identity_later() {
        let home = tempfile::tempdir().unwrap();
        let plain = home.path().join("notes");
        std::fs::create_dir_all(&plain).unwrap();
        let before = of(&plain);
        assert_eq!(before.ids.len(), 1);
        repo(&plain, None);
        assert_eq!(of(&plain).ids, before.ids, "a repository with no remote");
        repo(&plain, Some("git@git.example.com:me/notes.git"));
        let after = of(&plain);
        assert_eq!(after.ids.len(), 2);
        assert_eq!(after.ids[1], before.ids[0], "the old memory is still read");
    }

    #[test]
    fn a_linked_work_tree_reads_the_remotes_of_its_repository() {
        let home = tempfile::tempdir().unwrap();
        let main = home.path().join("main");
        repo(&main, Some("git@git.example.com:team/app.git"));
        let linked = home.path().join("linked");
        let git_dir = main.join(".git/worktrees/linked");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("commondir"), "../..\n").unwrap();
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", git_dir.display()),
        )
        .unwrap();
        assert_eq!(of(&linked).write_id(), of(&main).write_id());
    }
}
