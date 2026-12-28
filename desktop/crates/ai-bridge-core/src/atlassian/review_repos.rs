//! The app's own copies of Bitbucket repositories, which the agent that reviews a pull request
//! reads: `~/.ai-bridge/review-repos/<id>.git`, one bare repository per repository on the server.
//!
//! A review by the agent needs the branch's code in a folder, and the user's clones are the
//! user's: the app fetches into one or adds a checkout to it only when the user picked it for a
//! review. Every other review, the automatic ones included, reads a copy the app keeps itself. It
//! is made at the first review of a repository and fetched into at each review: the pull
//! request's branch, from its own repository (a fork's, for a pull request from a fork), to
//! `refs/reviews/<id>`. The refs stay, so the next fetch brings only what is new. Each review
//! makes a checkout of the commit under review (`git worktree add --detach`) in the temp folder
//! and removes it when the review is over, however it ended.
//!
//! The fetch is the user's own git, so their proxy and TLS settings hold, over HTTPS to the clone
//! address Bitbucket Data Center documents (`<server>/scm/<PROJECT>/<repo>.git`). The token goes
//! as `Authorization: Bearer`, the way Bitbucket documents its HTTP access tokens for git, set for
//! the server's address only (`http.<server>/.extraHeader`) through git's `GIT_CONFIG_*`
//! variables. A git older than 2.31 does not read those, so the server refuses the request and git
//! asks a credential helper: the only one that runs is the app's own, set for the server's address,
//! which answers with the token's user and the token as its password, as Bitbucket documents for
//! git over HTTPS. It reads both from the environment; the token is never on a command line or in
//! a file. No helper of the user's runs (one may open a window, or ask which helper to use, and
//! wait for an answer nobody gives), nothing asks for anything (`GIT_TERMINAL_PROMPT=0`,
//! `GCM_INTERACTIVE=never`, an empty `GIT_ASKPASS`), and Git LFS files are not downloaded
//! (`GIT_LFS_SKIP_SMUDGE=1`). The files are the author's, so no git hook runs, and no filter
//! program for a checkout, whatever the user's own config names (`vcs::safe_git`).
//!
//! One copy is fetched into, and has a checkout made or removed, by one review at a time; the
//! agent reads its checkout without holding it. A copy can be deleted at any time between reviews:
//! the next review fetches it again.

use super::bitbucket::{self, Repo};
use super::Server;
use crate::cli::command::{Command, CommandError, CommandOptions};
use crate::cli::env::Env;
use crate::vcs::safe_git;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The folder under `~/.ai-bridge` that holds the copies.
pub const DIR_NAME: &str = "review-repos";
/// The start of the name of a review's checkout in the temp folder: `ai-bridge-review-<uuid>`.
pub const CHECKOUT_PREFIX: &str = "ai-bridge-review-";

/// A new folder for a review's checkout, under the temp folder.
pub fn new_checkout_path() -> PathBuf {
    std::env::temp_dir().join(format!("{CHECKOUT_PREFIX}{}", uuid::Uuid::new_v4()))
}

/// Whether `cwd` is a review's checkout: a folder named `ai-bridge-review-<uuid>`. The chats the
/// reviewing agent has there are the app's own, not the user's, so no list of chats shows them.
pub fn is_checkout(cwd: &str) -> bool {
    let name = cwd
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("");
    name.strip_prefix(CHECKOUT_PREFIX)
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

const GIT: &str = crate::vcs::safe_git::GIT;
/// A first fetch brings the whole history of a large repository.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Making or removing a checkout, and the rest of what is done in a copy.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// The clone address of a repository on the server, in the documented HTTP shape.
pub fn clone_url(base: &str, repo: &Repo) -> String {
    format!(
        "{}/scm/{}/{}.git",
        base.trim_end_matches('/'),
        bitbucket::segment(&repo.project_key),
        bitbucket::segment(&repo.slug)
    )
}

/// Where the copy of one repository of one server is. Bitbucket matches keys and slugs without
/// regard to case, and so does this.
pub fn copy_path(data_dir: &Path, base: &str, repo: &Repo) -> PathBuf {
    let named = format!(
        "{}\n{}\n{}",
        base.trim_end_matches('/').to_lowercase(),
        repo.project_key.to_lowercase(),
        repo.slug.to_lowercase()
    );
    let id: String = Sha256::digest(named.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    data_dir.join(DIR_NAME).join(format!("{id}.git"))
}

/// Where the pull request's branch is fetched from: the repository it comes from, which is the
/// target's own unless the pull request comes from a fork, and the branch's name.
pub fn branch_source(
    base: &str,
    target: &Repo,
    pull_request: &Value,
) -> Result<(String, String), String> {
    let from = &pull_request["fromRef"];
    let branch = bitbucket::branch_name(from["id"].as_str().unwrap_or(""))
        .ok_or("Bitbucket did not name the pull request's branch.")?
        .to_owned();
    let repository = &from["repository"];
    let source = match (
        repository["project"]["key"].as_str(),
        repository["slug"].as_str(),
    ) {
        (Some(key), Some(slug)) => Repo::new(key, slug)?,
        _ => target.clone(),
    };
    Ok((clone_url(base, &source), branch))
}

/// The ref a pull request's branch is fetched to in the copy.
fn review_ref(id: u64) -> String {
    format!("refs/reviews/{id}")
}

/// One review at a time in each copy.
fn lock_of(path: &Path) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Arc::clone(locks.entry(path.to_owned()).or_default())
}

/// The app's credential helper, as git runs a helper that starts with `!`: through `sh`, with
/// `get`, `store` or `erase` after it. It answers only `get`, with what the environment holds.
const HELPER: &str = "!f() { test \"$1\" = get || return 0; echo \"username=$AI_BRIDGE_GIT_USER\"; echo \"password=$AI_BRIDGE_GIT_TOKEN\"; }; f";

/// `scheme://host[:port]` of an address, which git matches a `credential.<url>.*` key by; none
/// for an address without a host or with a user in it.
fn origin(base: &str) -> Option<&str> {
    let (scheme, rest) = base.split_once("://")?;
    let end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..end];
    (!scheme.is_empty() && !host.is_empty() && !host.contains('@'))
        .then(|| &base[..scheme.len() + 3 + end])
}

/// What git says when the server refused the fetch without a password it accepted.
fn refused(said: &str) -> bool {
    [
        "could not read Username",
        "could not read Password",
        "Authentication failed",
        "Logon failed",
        "returned error: 401",
        "returned error: 403",
    ]
    .iter()
    .any(|sign| said.contains(sign))
}

/// What git printed when it failed, or the failure itself.
fn words(error: &CommandError) -> String {
    let said = [error.stderr.trim(), error.stdout.trim()]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if said.is_empty() {
        error.to_string()
    } else {
        said
    }
}

/// What a fetch signs in with: the server's address, its token, and the user the token belongs
/// to, when the server named them.
#[derive(Clone)]
struct Auth {
    base: String,
    token: String,
    user: Option<String>,
}

/// The app's copy of one repository.
#[derive(Clone)]
pub struct RepoCopy {
    path: PathBuf,
    /// For the fetch.
    auth: Option<Auth>,
}

impl RepoCopy {
    /// The copy of `repo` on `server`, made at its first fetch.
    pub fn of(data_dir: &Path, server: &Server, repo: &Repo) -> Self {
        Self {
            path: copy_path(data_dir, &server.base, repo),
            auth: server
                .token
                .as_deref()
                .map(str::trim)
                .filter(|token| !token.is_empty())
                .map(|token| Auth {
                    base: server.base.trim_end_matches('/').to_owned(),
                    token: token.to_owned(),
                    user: None,
                }),
        }
    }

    /// The user the token belongs to (Bitbucket's `X-AUSERNAME`), whom the app's credential helper
    /// names when the server refuses the `Authorization` header or git did not send it.
    pub fn with_user(mut self, user: Option<String>) -> Self {
        if let Some(auth) = &mut self.auth {
            auth.user = user
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty());
        }
        self
    }

    /// A copy at `path`, fetched with no token (a test's local repository).
    #[cfg(test)]
    pub fn at(path: PathBuf) -> Self {
        Self { path, auth: None }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The variables every git command in a copy runs with. The token is among them only for a
    /// fetch, and only for the server's own address.
    fn env(&self, network: bool) -> Env {
        let mut env = Env::new()
            .with("GIT_TERMINAL_PROMPT", "0")
            .with("GCM_INTERACTIVE", "never")
            .with("GIT_ASKPASS", "")
            .with("GIT_LFS_SKIP_SMUDGE", "1");
        if let (true, Some(auth)) = (network, &self.auth) {
            env = env
                .with("GIT_CONFIG_COUNT", "1")
                .with(
                    "GIT_CONFIG_KEY_0",
                    format!("http.{}/.extraHeader", auth.base),
                )
                .with(
                    "GIT_CONFIG_VALUE_0",
                    format!("Authorization: Bearer {}", auth.token),
                );
            if let Some(user) = &auth.user {
                env = env
                    .with("AI_BRIDGE_GIT_USER", user.as_str())
                    .with("AI_BRIDGE_GIT_TOKEN", auth.token.as_str());
            }
        }
        env
    }

    /// What a fetch puts before its own arguments: the credential helpers git would ask are
    /// cleared, and with the token's user known the app's own helper answers for the server's
    /// address. A local command asks for no password and gets none of this.
    fn credential_args(&self, network: bool) -> Vec<String> {
        if !network {
            return Vec::new();
        }
        let mut args = vec!["-c".to_owned(), "credential.helper=".to_owned()];
        if let Some(auth) = self.auth.as_ref().filter(|auth| auth.user.is_some()) {
            let key = origin(&auth.base).map_or_else(
                || "credential.helper".to_owned(),
                |origin| format!("credential.{origin}.helper"),
            );
            args.push("-c".to_owned());
            args.push(format!("{key}={HELPER}"));
        }
        args
    }

    async fn git(&self, cwd: &Path, args: Vec<String>, network: bool) -> Result<String, String> {
        let timeout = if network {
            FETCH_TIMEOUT
        } else {
            LOCAL_TIMEOUT
        };
        let mut all = safe_git::without_hooks().map_err(|refused| refused.to_string())?;
        all.extend(self.credential_args(network));
        all.extend(args);
        Command::new(GIT, all)
            .with_options(CommandOptions {
                cwd: Some(cwd.to_owned()),
                timeout: Some(timeout),
                env: Some(self.env(network)),
                ..CommandOptions::default()
            })
            .exec()
            .await
            .map(|done| done.stdout)
            .map_err(|error| words(&error))
    }

    /// The bare repository, made when it is not there yet. `origin` names the target repository,
    /// so the copy says what it is a copy of; nothing is fetched by that name.
    async fn ensure(&self, origin: &str) -> Result<(), String> {
        if self.path.join("HEAD").is_file() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.path).map_err(|error| error.to_string())?;
        let path = self.path.to_string_lossy().into_owned();
        self.git(
            &self.path,
            vec!["init".into(), "--bare".into(), "--quiet".into(), path],
            false,
        )
        .await?;
        self.git(
            &self.path,
            vec![
                "config".into(),
                "remote.origin.url".into(),
                origin.to_owned(),
            ],
            false,
        )
        .await
        .map(|_| ())
    }

    /// Fetch the pull request's branch from `url` into the copy, making the copy first when
    /// there is none. `origin` is the target repository's address.
    pub async fn fetch(
        &self,
        origin: &str,
        url: &str,
        branch: &str,
        id: u64,
    ) -> Result<(), String> {
        self.fetch_ref(origin, url, &format!("refs/heads/{branch}"), id)
            .await
    }

    /// Fetch the pull request's own ref from the target repository, which Bitbucket Data Center
    /// keeps when the branch itself is gone (a merged pull request whose branch was deleted).
    pub async fn fetch_pull_request(&self, origin: &str, id: u64) -> Result<(), String> {
        self.fetch_ref(origin, origin, &format!("refs/pull-requests/{id}/from"), id)
            .await
    }

    async fn fetch_ref(
        &self,
        origin: &str,
        url: &str,
        source: &str,
        id: u64,
    ) -> Result<(), String> {
        let lock = lock_of(&self.path);
        let _held = lock.lock().await;
        self.ensure(origin).await?;
        self.git(
            &self.path,
            vec![
                "fetch".into(),
                "--no-tags".into(),
                "--quiet".into(),
                url.to_owned(),
                format!("+{source}:{}", review_ref(id)),
            ],
            true,
        )
        .await
        .map(|_| ())
        .map_err(|said| {
            if refused(&said) {
                format!("Bitbucket did not let git in with the token: {said}")
            } else {
                said
            }
        })
    }

    /// A checkout of `commit` at `into`, a folder that does not exist yet.
    pub async fn add_checkout(&self, commit: &str, into: &Path) -> Result<(), String> {
        let lock = lock_of(&self.path);
        let _held = lock.lock().await;
        let mut args = safe_git::without_programs(&self.path)
            .await
            .map_err(|refused| refused.to_string())?;
        args.extend([
            "worktree".to_owned(),
            "add".to_owned(),
            "--detach".to_owned(),
            "--quiet".to_owned(),
            into.to_string_lossy().into_owned(),
            commit.to_owned(),
        ]);
        self.git(&self.path, args, false).await.map(|_| ())
    }

    /// Remove a checkout made by [`Self::add_checkout`], and what git kept of it. Nothing is said
    /// when it is gone already.
    pub async fn remove_checkout(&self, checkout: &Path) {
        let lock = lock_of(&self.path);
        let _held = lock.lock().await;
        let _ = self
            .git(
                &self.path,
                vec![
                    "worktree".into(),
                    "remove".into(),
                    "--force".into(),
                    checkout.to_string_lossy().into_owned(),
                ],
                false,
            )
            .await;
        let _ = std::fs::remove_dir_all(checkout);
        let _ = self
            .git(&self.path, vec!["worktree".into(), "prune".into()], false)
            .await;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn repo(key: &str, slug: &str) -> Repo {
        Repo::new(key, slug).unwrap()
    }

    #[test]
    fn a_repository_has_one_copy_whatever_the_case_of_its_names() {
        let data = Path::new("/home/me/.ai-bridge");
        let base = "https://git.example.com/bitbucket";
        let one = copy_path(data, base, &repo("PRJ", "app"));
        assert_eq!(
            one,
            copy_path(
                data,
                "https://GIT.example.com/bitbucket/",
                &repo("prj", "APP")
            )
        );
        assert_ne!(one, copy_path(data, base, &repo("PRJ", "api")));
        assert_ne!(
            one,
            copy_path(data, "https://other.example.com", &repo("PRJ", "app"))
        );
        assert!(one.starts_with(data.join("review-repos")));
        let name = one.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name.len(), 32 + ".git".len());
        assert!(name
            .trim_end_matches(".git")
            .bytes()
            .all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn the_branch_comes_from_its_own_repository_a_forks_included() {
        let base = "https://git.example.com/ctx";
        let target = repo("PRJ", "app");
        assert_eq!(
            clone_url(base, &repo("~me", "app")),
            "https://git.example.com/ctx/scm/~me/app.git"
        );
        let same = json!({"fromRef": {"id": "refs/heads/feature/PRJ-1-fix", "repository": {"slug": "app", "project": {"key": "PRJ"}}}});
        assert_eq!(
            branch_source(base, &target, &same).unwrap(),
            (
                "https://git.example.com/ctx/scm/PRJ/app.git".to_owned(),
                "feature/PRJ-1-fix".to_owned()
            )
        );
        let fork = json!({"fromRef": {"id": "refs/heads/fix", "repository": {"slug": "app-fork", "project": {"key": "~me"}}}});
        assert_eq!(
            branch_source(base, &target, &fork).unwrap().0,
            "https://git.example.com/ctx/scm/~me/app-fork.git"
        );
        let unnamed = json!({"fromRef": {"id": "refs/heads/fix"}});
        assert_eq!(
            branch_source(base, &target, &unnamed).unwrap().0,
            "https://git.example.com/ctx/scm/PRJ/app.git"
        );
        let bad = json!({"fromRef": {"id": "refs/heads/-x"}});
        assert!(branch_source(base, &target, &bad).is_err());
    }

    #[test]
    fn the_token_goes_only_to_a_fetch_and_only_to_the_server() {
        let server = Server {
            product: super::super::Product::Bitbucket,
            base: "https://git.example.com/ctx".into(),
            token: Some(" secret ".into()),
        };
        let copy = RepoCopy::of(Path::new("/data"), &server, &repo("PRJ", "app"));
        let fetch = copy.env(true);
        assert_eq!(fetch.get("GIT_CONFIG_COUNT"), Some("1"));
        assert_eq!(
            fetch.get("GIT_CONFIG_KEY_0"),
            Some("http.https://git.example.com/ctx/.extraHeader")
        );
        assert_eq!(
            fetch.get("GIT_CONFIG_VALUE_0"),
            Some("Authorization: Bearer secret")
        );
        assert_eq!(fetch.get("GIT_TERMINAL_PROMPT"), Some("0"));
        assert_eq!(fetch.get("GCM_INTERACTIVE"), Some("never"));
        assert_eq!(fetch.get("GIT_ASKPASS"), Some(""));
        assert_eq!(fetch.get("GIT_LFS_SKIP_SMUDGE"), Some("1"));
        // Without the token's user the helper has nobody to name, and git asks no helper at all.
        assert_eq!(fetch.get("AI_BRIDGE_GIT_TOKEN"), None);
        assert_eq!(copy.credential_args(true), ["-c", "credential.helper="]);
        let local = copy.env(false);
        assert_eq!(local.get("GIT_CONFIG_VALUE_0"), None);
        assert_eq!(local.get("GIT_CONFIG_COUNT"), None);
        assert!(copy.credential_args(false).is_empty());

        // With the user, the helper answers for the server's address only, and reads the token
        // from the environment: no argument holds it.
        let named = copy.clone().with_user(Some(" j.doe ".into()));
        let fetch = named.env(true);
        assert_eq!(fetch.get("AI_BRIDGE_GIT_USER"), Some("j.doe"));
        assert_eq!(fetch.get("AI_BRIDGE_GIT_TOKEN"), Some("secret"));
        assert_eq!(
            fetch.get("GIT_CONFIG_VALUE_0"),
            Some("Authorization: Bearer secret")
        );
        let args = named.credential_args(true);
        assert_eq!(args[..2], ["-c", "credential.helper="]);
        assert_eq!(
            args[3],
            format!("credential.https://git.example.com.helper={HELPER}")
        );
        assert!(args.iter().all(|arg| !arg.contains("secret")));
        assert_eq!(named.env(false).get("AI_BRIDGE_GIT_TOKEN"), None);
        assert_eq!(
            copy.clone()
                .with_user(Some("  ".into()))
                .env(true)
                .get("AI_BRIDGE_GIT_USER"),
            None
        );

        let anonymous = RepoCopy::of(
            Path::new("/data"),
            &Server {
                token: None,
                ..server
            },
            &repo("PRJ", "app"),
        )
        .with_user(Some("j.doe".into()));
        assert_eq!(anonymous.env(true).get("GIT_CONFIG_COUNT"), None);
        assert_eq!(anonymous.env(true).get("AI_BRIDGE_GIT_USER"), None);
        assert_eq!(
            anonymous.credential_args(true),
            ["-c", "credential.helper="]
        );
    }

    #[test]
    fn a_credential_key_names_the_servers_scheme_host_and_port() {
        assert_eq!(
            origin("https://git.example.com/ctx"),
            Some("https://git.example.com")
        );
        assert_eq!(
            origin("https://git.example.com:8443"),
            Some("https://git.example.com:8443")
        );
        assert_eq!(origin("https://me@git.example.com/ctx"), None);
        assert_eq!(origin("git.example.com/ctx"), None);
        assert_eq!(origin("https:///ctx"), None);
    }

    #[test]
    fn a_refused_fetch_says_so() {
        assert!(refused(
            "fatal: could not read Username for 'https://git.example.com': terminal prompts disabled"
        ));
        assert!(refused(
            "Logon failed, use ctrl+c to cancel basic credential prompt."
        ));
        assert!(refused(
            "fatal: unable to access 'https://git.example.com/scm/a.git/': The requested URL returned error: 403"
        ));
        assert!(!refused("fatal: couldn't find remote ref refs/heads/gone"));
        assert!(!refused("Command timed out."));
    }

    /// The helper as git runs it, through `sh`: `git credential fill` gets the user and the token
    /// from it for the server, and nothing for any other address, where no helper of the user's
    /// answers either.
    #[test]
    fn the_apps_helper_answers_git_for_the_server_only() {
        if !have_git() {
            eprintln!("skipped: git is not installed");
            return;
        }
        let server = Server {
            product: super::super::Product::Bitbucket,
            base: "https://git.example.com/ctx".into(),
            token: Some("s3cret-token".into()),
        };
        let copy = RepoCopy::of(Path::new("/data"), &server, &repo("PRJ", "app"))
            .with_user(Some("j.doe".into()));
        let fill = |host: &str| {
            use std::io::Write;
            let mut command = std::process::Command::new("git");
            command
                .args(copy.credential_args(true))
                .args(["credential", "fill"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            for (name, value) in copy.env(true).iter() {
                command.env(name, value);
            }
            let mut child = command.spawn().expect("git runs");
            child
                .stdin
                .take()
                .unwrap()
                .write_all(format!("protocol=https\nhost={host}\n\n").as_bytes())
                .unwrap();
            child.wait_with_output().unwrap()
        };
        let ours = fill("git.example.com");
        let said = String::from_utf8_lossy(&ours.stdout);
        assert!(
            ours.status.success(),
            "{}",
            String::from_utf8_lossy(&ours.stderr)
        );
        assert!(said.contains("username=j.doe"), "{said}");
        assert!(said.contains("password=s3cret-token"), "{said}");
        let other = fill("other.example.com");
        assert!(!other.status.success());
        assert!(!String::from_utf8_lossy(&other.stdout).contains("s3cret-token"));
    }

    pub(crate) fn have_git() -> bool {
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|done| done.status.success())
    }

    pub(crate) fn git(cwd: &Path, args: &[&str]) -> String {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .expect("git runs");
        assert!(
            done.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    fn commit(dir: &Path, file: &str, text: &str) -> String {
        std::fs::write(dir.join(file), text).unwrap();
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", text]);
        git(dir, &["rev-parse", "HEAD"])
    }

    /// A repository whose own files are a hook and the attribute that picks a filter, with a config
    /// that would run both, as a user's own can (`core.hooksPath=.husky`). Its commit, and the
    /// files the two programs would leave behind.
    pub(crate) fn with_programs(repository: &Path, marks: &Path) -> (String, [PathBuf; 2]) {
        let [hook, filter] = ["hook-ran", "filter-ran"].map(|name| marks.join(name));
        let shown = |path: &Path| path.to_string_lossy().replace('\\', "/");
        std::fs::create_dir_all(repository.join(".hooks")).unwrap();
        let script = format!("#!/bin/sh\necho ran > '{}'\n", shown(&hook));
        for name in ["post-checkout", "reference-transaction"] {
            let path = repository.join(".hooks").join(name);
            std::fs::write(&path, &script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        std::fs::write(repository.join(".gitattributes"), "*.txt filter=mark\n").unwrap();
        std::fs::write(repository.join("a.txt"), "one\n").unwrap();
        git(repository, &["add", "-A"]);
        git(repository, &["commit", "-q", "-m", "programs"]);
        let commit = git(repository, &["rev-parse", "HEAD"]);
        name_programs(repository, &filter);
        (commit, [hook, filter])
    }

    pub(crate) fn name_programs(repository: &Path, filter: &Path) {
        let filter = filter.to_string_lossy().replace('\\', "/");
        let smudge = format!("sh -c 'echo ran > \"{filter}\"; cat'");
        git(repository, &["config", "core.hooksPath", ".hooks"]);
        git(repository, &["config", "filter.mark.smudge", &smudge]);
        git(repository, &["config", "filter.mark.required", "true"]);
    }

    pub(crate) fn author(root: &Path) -> PathBuf {
        let author = root.join("author");
        std::fs::create_dir(&author).unwrap();
        git(&author, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.email", "test@example.com"),
            ("user.name", "test"),
            ("commit.gpgsign", "false"),
        ] {
            git(&author, &["config", key, value]);
        }
        author
    }

    #[tokio::test]
    async fn a_checkout_in_a_copy_runs_no_program_the_branch_can_choose() {
        if !have_git() {
            eprintln!("skipped: git is not installed");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let author = author(root.path());
        let (commit, marks) = with_programs(&author, root.path());
        let url = author.to_string_lossy().into_owned();
        let copy = RepoCopy::at(root.path().join("x.git"));
        copy.fetch(&url, &url, "main", 7).await.unwrap();
        name_programs(copy.path(), &marks[1]);
        let checkout = root.path().join("review");
        copy.add_checkout(&commit, &checkout).await.unwrap();
        assert!(checkout.join("a.txt").is_file());
        copy.fetch(&url, &url, "main", 8).await.unwrap();
        copy.remove_checkout(&checkout).await;
        assert!(!checkout.exists());
        assert!(marks.iter().all(|mark| !mark.exists()), "{marks:?}");
        // The same checkout with nothing in the way runs both, so the test can see them.
        let shown = checkout.to_string_lossy().into_owned();
        git(
            copy.path(),
            &["worktree", "add", "-q", "--detach", &shown, &commit],
        );
        assert!(marks.iter().all(|mark| mark.exists()), "{marks:?}");
    }

    #[tokio::test]
    async fn a_copy_is_made_fetched_into_and_checked_out_without_touching_any_clone() {
        if !have_git() {
            eprintln!("skipped: git is not installed");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let origin = root.path().join("origin.git");
        std::fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "--bare", "-b", "main"]);
        let url = origin.to_string_lossy().into_owned();
        let author = root.path().join("author");
        git(root.path(), &["clone", "-q", &url, "author"]);
        for (key, value) in [
            ("user.email", "test@example.com"),
            ("user.name", "test"),
            ("commit.gpgsign", "false"),
        ] {
            git(&author, &["config", key, value]);
        }
        git(&author, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        commit(&author, "a.txt", "one");
        git(&author, &["push", "-q", "origin", "main"]);
        git(&author, &["switch", "-q", "-c", "feature/PRJ-1-fix"]);
        let first = commit(&author, "b.txt", "two");
        git(&author, &["push", "-q", "origin", "feature/PRJ-1-fix"]);

        let copy = RepoCopy::at(root.path().join("data").join(DIR_NAME).join("x.git"));
        copy.fetch(&url, &url, "feature/PRJ-1-fix", 7)
            .await
            .unwrap();
        assert_eq!(git(copy.path(), &["rev-parse", "refs/reviews/7"]), first);
        assert_eq!(git(copy.path(), &["config", "remote.origin.url"]), url);
        let checkout = root.path().join("review-1");
        copy.add_checkout(&first, &checkout).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(checkout.join("b.txt")).unwrap(),
            "two"
        );
        assert_eq!(git(&checkout, &["rev-parse", "HEAD"]), first);

        // The author pushed again: the next fetch brings it, and the first checkout stays as it was.
        let second = commit(&author, "c.txt", "three");
        git(&author, &["push", "-q", "origin", "feature/PRJ-1-fix"]);
        copy.fetch(&url, &url, "feature/PRJ-1-fix", 7)
            .await
            .unwrap();
        let again = root.path().join("review-2");
        copy.add_checkout(&second, &again).await.unwrap();
        assert!(again.join("c.txt").is_file());
        assert!(!checkout.join("c.txt").exists());

        copy.remove_checkout(&checkout).await;
        copy.remove_checkout(&again).await;
        assert!(!checkout.exists() && !again.exists());
        let listed = git(copy.path(), &["worktree", "list", "--porcelain"]);
        assert_eq!(listed.matches("worktree ").count(), 1, "{listed}");
        // Removing one that is gone says nothing and breaks nothing.
        copy.remove_checkout(&checkout).await;
    }

    #[test]
    fn a_review_checkout_is_known_by_its_folder_name() {
        let checkout = new_checkout_path();
        assert!(is_checkout(checkout.to_str().unwrap()));
        let id = uuid::Uuid::new_v4();
        assert!(is_checkout(&format!(
            r"\\?\C:\Users\me\AppData\Local\Temp\ai-bridge-review-{id}"
        )));
        assert!(is_checkout(&format!("/tmp/ai-bridge-review-{id}/")));
        assert!(!is_checkout("/home/me/ai-bridge-review-notes"));
        assert!(!is_checkout(&format!("/tmp/ai-bridge-review-{id}/src")));
        assert!(!is_checkout("/home/me/project"));
    }
}
