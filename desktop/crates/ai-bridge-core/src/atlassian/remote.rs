//! Which Bitbucket repository a local folder is a clone of, from its git remotes.
//!
//! Bitbucket Data Center clone addresses have two documented shapes:
//! `https://host[:port][/context]/scm/<PROJECT>/<repo>.git` and
//! `ssh://git@host[:port]/<PROJECT>/<repo>.git` (a personal repository's project is `~user`).
//! An HTTP remote belongs to the server when its host, port and context path are the server's; an
//! SSH remote when its host is (the SSH port is the server's own and not in the address).

use crate::vcs::safe_git::{Limits, SafeGit};
use serde_json::{json, Value};
use std::time::Duration;

const READ: Limits = Limits {
    timeout: Duration::from_secs(15),
    max_buffer: 1024 * 1024,
};

/// One repository on the server: its project key and slug, as the clone address spells them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub project_key: String,
    pub slug: String,
}

fn strip_git(name: &str) -> &str {
    name.strip_suffix(".git").unwrap_or(name)
}

/// `<PROJECT>/<repo>[.git]`, when that is all the path holds.
fn project_and_slug(path: &str) -> Option<Repository> {
    let mut parts = path.trim_matches('/').split('/');
    let project = parts.next()?;
    let slug = strip_git(parts.next()?);
    if parts.next().is_some() || project.is_empty() || slug.is_empty() {
        return None;
    }
    let project = percent_decode(project);
    let slug = percent_decode(slug);
    Some(Repository {
        project_key: project,
        slug,
    })
}

/// `%7E` and the like in a path segment (a personal project `~user` is often written `%7Euser`).
/// `+` stays `+`: this is a path, not a form.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let Some(byte) = text
                .get(i + 1..i + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// The repository `remote` points at on the server at `base`, or `None` when it is somewhere else.
pub fn repository_of(base: &str, remote: &str) -> Option<Repository> {
    let base = url::Url::parse(base).ok()?;
    let base_host = base.host_str()?.to_ascii_lowercase();
    let remote = remote.trim();
    // `git@host:PROJECT/repo.git`, the scp-like form: no scheme, a colon before the path.
    if !remote.contains("://") {
        let (user_host, path) = remote.split_once(':')?;
        let host = user_host.rsplit('@').next()?.to_ascii_lowercase();
        return (host == base_host)
            .then(|| project_and_slug(path))
            .flatten();
    }
    let url = url::Url::parse(remote).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if host != base_host {
        return None;
    }
    match url.scheme() {
        "ssh" => project_and_slug(url.path()),
        "http" | "https" => {
            if url.port_or_known_default() != base.port_or_known_default() {
                return None;
            }
            let context = base.path().trim_end_matches('/');
            let rest = url.path().strip_prefix(context)?;
            let rest = rest.strip_prefix("/scm/")?;
            project_and_slug(rest)
        }
        _ => None,
    }
}

/// `git remote -v` as (name, address) pairs, fetch addresses only, in git's order.
pub fn parse_remotes(output: &str) -> Vec<(String, String)> {
    let mut remotes: Vec<(String, String)> = Vec::new();
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let (Some(name), Some(address), kind) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if kind.is_some_and(|kind| kind != "(fetch)") {
            continue;
        }
        if !remotes.iter().any(|(known, _)| known == name) {
            remotes.push((name.to_owned(), address.to_owned()));
        }
    }
    remotes
}

/// The Bitbucket repository of the folder `working_dir`: `origin` first, then the other remotes
/// in git's order. Never the remote's address itself, which may carry a user name.
pub async fn detect(base: &str, working_dir: &str) -> Result<Option<Value>, String> {
    let done = SafeGit::new()
        .exec(working_dir, &[], &["remote", "-v"], READ)
        .await
        .map_err(|error| format!("Could not read the git remotes of this folder: {error}"))?;
    let mut remotes = parse_remotes(&done.stdout);
    remotes.sort_by_key(|(name, _)| name != "origin");
    Ok(remotes.into_iter().find_map(|(name, address)| {
        repository_of(base, &address).map(|repository| {
            json!({
                "projectKey":repository.project_key,
                "slug":repository.slug,
                "remote":name,
            })
        })
    }))
}
