//! Which Bitbucket repository a local folder is a clone of, from its git remotes.
//!
//! Bitbucket Data Center clone addresses have two documented shapes:
//! `https://host[:port][/context]/scm/<PROJECT>/<repo>.git` and
//! `ssh://git@host[:port]/<PROJECT>/<repo>.git` (a personal repository's project is `~user`).
//! An HTTP remote belongs to the server when its host, port and context path are the server's; an
//! SSH remote when its host is (the SSH port is the server's own and not in the address).
//!
//! A server has more names than the address the user typed: its SSH base URL is often an address of
//! its own (an IP address), which its clone button shows and users clone from. So when no remote
//! is on the typed address, the server's own clone links name its other addresses, and a remote
//! on an IP address the typed host resolves to is the server's too.

use super::{client, Server};
use crate::vcs::safe_git::{Limits, SafeGit};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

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
pub async fn detect(server: &Server, working_dir: &str) -> Result<Option<Value>, String> {
    // In English whatever the user's locale: Settings tells a folder without Git by these words.
    let english = [("LC_ALL", "C".to_owned())];
    let done = SafeGit::new()
        .exec_with(working_dir, &english, &["remote", "-v"], READ, None)
        .await
        .map_err(|error| format!("Could not read the git remotes of this folder: {error}"))?;
    let mut remotes = parse_remotes(&String::from_utf8_lossy(&done.stdout));
    remotes.sort_by_key(|(name, _)| name != "origin");
    Ok(find(server, &remotes).await)
}

/// The repository of these remotes (`origin` first) on `server`: on its address, else on the
/// addresses its own clone links use, else on an IP address its host resolves to.
pub async fn find(server: &Server, remotes: &[(String, String)]) -> Option<Value> {
    if let Some(found) = first_match(std::slice::from_ref(&server.base), remotes) {
        return Some(found);
    }
    if remotes.is_empty() {
        return None;
    }
    let bases = server_clone_bases(server).await;
    if let Some(found) = first_match(&bases, remotes) {
        return Some(found);
    }
    first_match(&resolved_bases(&server.base, remotes).await, remotes)
}

/// The first remote, in the order given, that is a repository on one of `bases`, as
/// `{projectKey, slug, remote}`.
pub fn first_match(bases: &[String], remotes: &[(String, String)]) -> Option<Value> {
    remotes.iter().find_map(|(name, address)| {
        bases.iter().find_map(|base| {
            repository_of(base, address).map(|repository| {
                json!({
                    "projectKey":repository.project_key,
                    "slug":repository.slug,
                    "remote":name,
                })
            })
        })
    })
}

/// The server's other addresses, from a page of repositories (`GET /rest/api/1.0/repos`): each
/// clone link as a base [`repository_of`] takes. An HTTP link
/// `https://host[:port][/context]/scm/P/r.git` gives `https://host[:port][/context]`; an SSH link
/// `ssh://git@host:port/P/r.git` gives `ssh://host`, which takes SSH remotes only (an HTTP remote
/// has a known port that `ssh://` has not).
pub fn clone_bases(page: &Value) -> Vec<String> {
    let mut bases: Vec<String> = Vec::new();
    let links = page["values"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|repository| {
            repository["links"]["clone"]
                .as_array()
                .into_iter()
                .flatten()
        });
    for link in links {
        let Some(url) = link["href"]
            .as_str()
            .and_then(|href| url::Url::parse(href).ok())
        else {
            continue;
        };
        let Some(host) = url.host_str() else {
            continue;
        };
        let base = match url.scheme() {
            "ssh" => format!("ssh://{host}"),
            scheme @ ("http" | "https") => {
                let Some(at) = url.path().rfind("/scm/") else {
                    continue;
                };
                let port = url
                    .port()
                    .map(|port| format!(":{port}"))
                    .unwrap_or_default();
                format!("{scheme}://{host}{port}{}", &url.path()[..at])
            }
            _ => continue,
        };
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    bases
}

/// The host of a remote address, a URL or scp-like (`git@host:path`).
fn remote_host(remote: &str) -> Option<String> {
    let remote = remote.trim();
    if !remote.contains("://") {
        let (user_host, _) = remote.split_once(':')?;
        return Some(user_host.rsplit('@').next()?.to_ascii_lowercase());
    }
    Some(
        url::Url::parse(remote)
            .ok()?
            .host_str()?
            .to_ascii_lowercase(),
    )
}

/// `base` with its host replaced by each IP address a remote is on and `base`'s host resolves to:
/// a clone made over the server's IP address. Only remotes on an IP address count, so no other
/// host is looked up.
pub async fn resolved_bases(base: &str, remotes: &[(String, String)]) -> Vec<String> {
    let addresses: Vec<(String, IpAddr)> = remotes
        .iter()
        .filter_map(|(_, address)| remote_host(address))
        .filter_map(|host| {
            let ip = host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse()
                .ok()?;
            Some((host, ip))
        })
        .collect();
    if addresses.is_empty() {
        return Vec::new();
    }
    let Ok(url) = url::Url::parse(base) else {
        return Vec::new();
    };
    let Some(host) = url.host_str().map(str::to_owned) else {
        return Vec::new();
    };
    let looked_up = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((host.as_str(), 0)),
    )
    .await;
    let Ok(Ok(resolved)) = looked_up else {
        return Vec::new();
    };
    let resolved: Vec<IpAddr> = resolved.map(|address| address.ip()).collect();
    let mut bases = Vec::new();
    for (named, ip) in addresses {
        if !resolved.contains(&ip) {
            continue;
        }
        let mut other = url.clone();
        if other.set_host(Some(&named)).is_ok() {
            let other = other.as_str().trim_end_matches('/').to_owned();
            if !bases.contains(&other) {
                bases.push(other);
            }
        }
    }
    bases
}

/// How long the server's clone links are kept, and how long a failure to read them is.
const CLONE_BASES_KEPT: Duration = Duration::from_secs(10 * 60);
const CLONE_BASES_FAILURE_KEPT: Duration = Duration::from_secs(60);

/// Per server address: until when its clone bases hold, and the bases.
type KeptBases = Mutex<HashMap<String, (Instant, Vec<String>)>>;

/// The bases of the server's own clone links, read with the token from one repository it lists
/// and kept a while per server address. None without a token or when the server cannot say.
async fn server_clone_bases(server: &Server) -> Vec<String> {
    static KEPT: OnceLock<KeptBases> = OnceLock::new();
    if server.token.is_none() {
        return Vec::new();
    }
    let kept = KEPT.get_or_init(|| Mutex::new(HashMap::new()));
    let known = kept
        .lock()
        .ok()
        .and_then(|map| map.get(&server.base).cloned());
    if let Some((until, bases)) = known {
        if Instant::now() < until {
            return bases;
        }
    }
    let (bases, kept_for) = match client::get(server, "/rest/api/1.0/repos?limit=1").await {
        Ok(reply) => (clone_bases(&reply.body), CLONE_BASES_KEPT),
        Err(_) => (Vec::new(), CLONE_BASES_FAILURE_KEPT),
    };
    if let Ok(mut map) = kept.lock() {
        map.insert(
            server.base.clone(),
            (Instant::now() + kept_for, bases.clone()),
        );
    }
    bases
}
