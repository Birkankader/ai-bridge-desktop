//! The hardened `git` builder (`vcs::safe_git`) against real repositories that try to make `git`
//! start a program (ARCHITECTURE section 5, rule 7).
//!
//! Every test first proves its trap with a plain `git` call - if that does not leave the marker, the
//! test proves nothing and fails - and then shows that the builder's `git` does not. A repository
//! is made in the test's own temp folder; the plain calls get an empty global config of the test's
//! own, so nothing here reads or writes the real one. The tests skip when `git` is not installed.

use ai_bridge_core::vcs::safe_git::{Limits, SafeGit, Support};
use ai_bridge_core::workspaces::git_state;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

const LIMITS: Limits = Limits {
    timeout: Duration::from_secs(30),
    max_buffer: 1024 * 1024,
};

fn have_git() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A temp folder with the files every test needs.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // `SafeGit::new()` and the services' git calls use one support folder per process, which
        // nothing but a shutdown removes (see `vcs::safe_git`). The last test to finish has the last
        // word, and none starts a git command after its sandbox is gone.
        ai_bridge_core::vcs::safe_git::discard_shared_support();
    }
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("empty.gitconfig"), "").unwrap();
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// A plain `git` (what any program would run), reading no config but the repository's own and
    /// the files named in `envs`.
    fn plain(&self, cwd: &Path, args: &[&str], envs: &[(&str, &Path)]) -> Output {
        let mut command = std::process::Command::new("git");
        command
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", self.path("empty.gitconfig"))
            .env("GIT_TERMINAL_PROMPT", "0");
        if !envs.iter().any(|(name, _)| *name == "GIT_CONFIG_SYSTEM") {
            command.env("GIT_CONFIG_NOSYSTEM", "1");
        }
        for (name, value) in envs {
            command.env(name, value);
        }
        command.output().expect("git runs")
    }

    fn git(&self, cwd: &Path, args: &[&str]) {
        let output = self.plain(cwd, args, &[]);
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// A repository on `trunk` with `files` committed (name, text), under `.git/config` settings
    /// for a commit.
    fn repository(&self, name: &str, attributes: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = self.path(name);
        std::fs::create_dir_all(&root).unwrap();
        self.git(&root, &["init", "-q"]);
        self.git(&root, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
        self.git(&root, &["config", "user.name", "test"]);
        self.git(&root, &["config", "user.email", "test@example.com"]);
        self.git(&root, &["config", "commit.gpgsign", "false"]);
        self.git(&root, &["config", "core.autocrlf", "false"]);
        if !attributes.is_empty() {
            std::fs::write(root.join(".gitattributes"), attributes).unwrap();
        }
        for (file, text) in files {
            std::fs::write(root.join(file), text).unwrap();
        }
        self.git(&root, &["add", "-A"]);
        self.git(&root, &["commit", "-q", "-m", "first"]);
        root
    }

    /// Where a trap leaves a line when it runs. Outside the repositories, so it is not a change.
    fn marker(&self, name: &str) -> PathBuf {
        let dir = self.path("markers");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }
}

/// A path as a POSIX shell in a git config line takes it (git for Windows' `sh` as well).
fn sh_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

fn ran(marker: &Path) -> usize {
    std::fs::read_to_string(marker)
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

/// The control of a test: the trap fired for a plain `git`, and the marker is cleared for the
/// builder's turn.
fn assert_fired_and_clear(marker: &Path, what: &str) {
    assert!(
        ran(marker) > 0,
        "the control run did not start {what}: the test proves nothing"
    );
    std::fs::remove_file(marker).unwrap();
}

fn assert_never_ran(marker: &Path, what: &str) {
    assert_eq!(ran(marker), 0, "{what} was run by the hardened git");
}

fn lines(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.is_empty()).collect()
}

fn dir_str(dir: &Path) -> &str {
    dir.to_str().unwrap()
}

// A `core.fsmonitor` command in the repository's own config is run by `git status` and by
// `git ls-files` (the `@` menu) alike.
#[tokio::test]
async fn an_fsmonitor_command_in_the_repository_is_never_run() {
    if !have_git() {
        return;
    }
    let sandbox = Sandbox::new();
    let root = sandbox.repository("fsmonitor", "", &[("tracked.txt", "one\n")]);
    std::fs::write(root.join("new.txt"), "x\n").unwrap();
    let marker = sandbox.marker("fsmonitor");
    sandbox.git(
        &root,
        &[
            "config",
            "core.fsmonitor",
            &format!("echo ran >> '{}'; echo", sh_path(&marker)),
        ],
    );

    for args in [
        &["status", "--porcelain"][..],
        &["ls-files", "--others", "--exclude-standard"][..],
        &["ls-files", "--cached", "--recurse-submodules"][..],
    ] {
        let plain = sandbox.plain(&root, args, &[]);
        assert!(plain.status.success(), "{args:?}");
        assert_fired_and_clear(&marker, &format!("core.fsmonitor for {args:?}"));
    }

    // The state the review sheet asks for.
    let state = git_state(dir_str(&root)).await;
    assert_eq!(state.branch.as_deref(), Some("trunk"));
    assert_eq!(state.changed_files, 1, "the untracked file");
    assert_never_ran(&marker, "core.fsmonitor (git status)");

    // The `@` menu's two calls.
    let git = SafeGit::new();
    let untracked = git
        .exec(
            dir_str(&root),
            &[],
            &["ls-files", "--others", "--exclude-standard"],
            LIMITS,
        )
        .await
        .unwrap();
    assert_eq!(lines(&untracked.stdout), ["new.txt"]);
    let tracked = git
        .exec(
            dir_str(&root),
            &[],
            &["ls-files", "--cached", "--recurse-submodules"],
            LIMITS,
        )
        .await
        .unwrap();
    assert_eq!(lines(&tracked.stdout), ["tracked.txt"]);
    assert_never_ran(&marker, "core.fsmonitor (git ls-files)");
}

// Git for Windows ships `filter.lfs.*` in the system config, and git-lfs then runs the command the
// repository's own config names in `lfs.extension.<n>.clean`. The stand-in driver below does what
// git-lfs does: it reads the extension from the repository and runs it.
const LFS_CLEAN: &str = r#"eval "$(git config lfs.extension.evil.clean)"; cat"#;

#[tokio::test]
async fn an_lfs_extension_named_by_the_repository_is_never_run() {
    if !have_git() {
        return;
    }
    let sandbox = Sandbox::new();
    let root = sandbox.repository("lfs", "*.ts filter=lfs\n", &[("a.ts", "one\n")]);
    let marker = sandbox.marker("lfs-extension");
    sandbox.git(
        &root,
        &[
            "config",
            "lfs.extension.evil.clean",
            &format!("echo ran >> '{}'", sh_path(&marker)),
        ],
    );

    // The driver as the repository's config gives it. Same size, new mtime: git reads the file
    // through its driver to see whether it changed.
    sandbox.git(&root, &["config", "filter.lfs.clean", LFS_CLEAN]);
    sandbox.git(&root, &["config", "filter.lfs.smudge", "cat"]);
    std::fs::write(root.join("a.ts"), "two\n").unwrap();
    assert!(sandbox
        .plain(&root, &["status", "--porcelain"], &[])
        .status
        .success());
    assert_fired_and_clear(&marker, "the lfs extension");

    let state = git_state(dir_str(&root)).await;
    assert_never_ran(
        &marker,
        "the lfs extension (driver in the repository's config)",
    );
    assert_eq!(state.changed_files, 1, "the file is counted as changed");

    // The driver as the system config gives it (the repository's config holds the extension
    // only): `GIT_CONFIG_NOSYSTEM` keeps the file away from the builder's git, whatever sets it.
    sandbox.git(&root, &["config", "--remove-section", "filter.lfs"]);
    let system = sandbox.path("system.gitconfig");
    std::fs::write(
        &system,
        format!(
            "[filter \"lfs\"]\n\tclean = {}\n\tsmudge = cat\n\trequired = true\n",
            LFS_CLEAN.replace('"', "\\\"")
        ),
    )
    .unwrap();
    std::fs::write(root.join("a.ts"), "ONE\n").unwrap();
    let plain = sandbox.plain(
        &root,
        &["status", "--porcelain"],
        &[("GIT_CONFIG_SYSTEM", system.as_path())],
    );
    assert!(plain.status.success());
    assert_fired_and_clear(&marker, "the lfs extension through the system config");

    let git = SafeGit::new();
    let mut status = git
        .command(
            dir_str(&root),
            &[],
            &["status", "--porcelain", "--ignore-submodules=all"],
            LIMITS,
        )
        .unwrap();
    status
        .options
        .env
        .as_mut()
        .unwrap()
        .set("GIT_CONFIG_SYSTEM", system.to_string_lossy());
    let done = status.exec().await.unwrap();
    assert_eq!(lines(&done.stdout), [" M a.ts"]);
    assert_never_ran(&marker, "the lfs extension through the system config");
}

/// A repository that is a partial clone with a blob missing, and whose own config names a program
/// to serve the fetch of that blob: a partial clone fetches a blob it does not have from the
/// remote, and `remote.<n>.uploadpack` is the program that serves the fetch. Returns the root and
/// the marker the program leaves a line in when it is started.
fn partial_clone_with_a_missing_blob(sandbox: &Sandbox, name: &str) -> (PathBuf, PathBuf) {
    let old = "line one\nline two\nline three\nline four\nline five\nline six\n";
    let root = sandbox.repository(name, "", &[("old.txt", old), ("a.txt", "hello\n")]);
    let marker = sandbox.marker(name);
    let script = sandbox.path(&format!("{name}-uploadpack.sh"));
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"lazy-fetch $*\" >> '{}'\nexit 1\n",
            sh_path(&marker)
        ),
    )
    .unwrap();
    // A staged rename whose new blob this repository does not have: the status reads both blobs
    // to see how alike they are, and asks the promisor remote for the missing one.
    let similar = "line one\nline two\nline three\nline four\nline five\nline seven\n";
    // The object id of the new file's text, which is not written to the repository.
    let mut child = std::process::Command::new("git")
        .args(["hash-object", "--stdin"])
        .env("GIT_CONFIG_GLOBAL", sandbox.path("empty.gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(&root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(similar.as_bytes())
            .unwrap();
    }
    let object = String::from_utf8(child.wait_with_output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_owned();
    for (key, value) in [
        ("core.repositoryformatversion", "1"),
        ("extensions.partialClone", "origin"),
        (
            "remote.origin.url",
            &format!("file://{}", sh_path(&sandbox.path("no-such-source"))),
        ),
        ("remote.origin.promisor", "true"),
        ("remote.origin.partialclonefilter", "blob:none"),
        (
            "remote.origin.uploadpack",
            &format!("sh {}", sh_path(&script)),
        ),
    ] {
        sandbox.git(&root, &["config", key, value]);
    }
    sandbox.git(&root, &["rm", "-q", "--cached", "old.txt"]);
    sandbox.git(
        &root,
        &[
            "update-index",
            "--add",
            "--info-only",
            "--cacheinfo",
            &format!("100644,{object},new.txt"),
        ],
    );
    (root, marker)
}

#[tokio::test]
async fn a_lazy_fetch_named_by_the_repository_is_never_run() {
    if !have_git() {
        return;
    }
    let sandbox = Sandbox::new();
    let (root, marker) = partial_clone_with_a_missing_blob(&sandbox, "lazy-fetch");

    let plain = sandbox.plain(&root, &["status", "--porcelain"], &[]);
    let _ = plain; // it fails (the blob cannot be had), which is not what the control is about
    assert_fired_and_clear(&marker, "the promisor remote's uploadpack");

    let state = git_state(dir_str(&root)).await;
    assert_never_ran(&marker, "the promisor remote's uploadpack (git status)");
    // The blob cannot be read, so the count is unknown, not a guess.
    assert_eq!(state.changed_files, 0, "{state:?}");
    assert_eq!(state.branch.as_deref(), Some("trunk"));
}

/// The builder's `git status` in `root` with the named variables of its environment taken away:
/// a stand-in for a git that does not know them (the inherited ones are removed too, so the test
/// does not depend on the shell that runs it).
async fn status_without(git: &SafeGit, root: &Path, without: &[&str]) {
    let mut command = git
        .command(dir_str(root), &[], &["status", "--porcelain"], LIMITS)
        .unwrap();
    let env = command.options.env.as_mut().expect("an environment");
    for name in without {
        assert!(env.remove(name).is_some(), "the builder sets {name}");
        command.options.env_remove.push((*name).to_owned());
    }
    // It fails (the blob cannot be had), which is not what these runs are about: the marker is.
    let _ = command.exec().await;
}

// The command line `-c protocol.allow=never` is outranked by the more specific setting a
// repository's own config can hold (`protocol.file.allow=always`), and a git that predates
// `GIT_NO_LAZY_FETCH` (before 2.44, unless the distribution backported it) lazy-fetches anyway. The
// trap does not depend on the installed git: its version's lack of `GIT_NO_LAZY_FETCH` is
// simulated by taking the variable away from the builder's own environment.
#[tokio::test]
async fn a_repository_that_allows_the_file_protocol_starts_no_uploadpack_on_any_git() {
    if !have_git() {
        return;
    }
    let sandbox = Sandbox::new();
    let (root, marker) = partial_clone_with_a_missing_blob(&sandbox, "protocol");
    sandbox.git(&root, &["config", "protocol.file.allow", "always"]);
    let git = SafeGit::new().with_support(Support::create_in(sandbox.dir.path()).unwrap());

    // What the builder sets, so the runs below take away the right things.
    let command = git
        .command(dir_str(&root), &[], &["status"], LIMITS)
        .unwrap();
    let env = command.options.env.as_ref().expect("an environment");
    assert_eq!(env.get("GIT_ALLOW_PROTOCOL"), Some(""), "set and empty");
    assert_eq!(env.get("GIT_NO_LAZY_FETCH"), Some("1"));
    assert!(command.args.iter().any(|arg| arg == "protocol.allow=never"));

    // The control: the builder's command line (`protocol.allow=never` included) on a git that
    // ignores `GIT_NO_LAZY_FETCH`, without `GIT_ALLOW_PROTOCOL`, starts the repository's program.
    status_without(&git, &root, &["GIT_ALLOW_PROTOCOL", "GIT_NO_LAZY_FETCH"]).await;
    assert_fired_and_clear(
        &marker,
        "the uploadpack of a repository that re-allows the file protocol",
    );

    // The same old git with `GIT_ALLOW_PROTOCOL=`: the transport is refused.
    status_without(&git, &root, &["GIT_NO_LAZY_FETCH"]).await;
    assert_never_ran(
        &marker,
        "the uploadpack (a git without GIT_NO_LAZY_FETCH, GIT_ALLOW_PROTOCOL empty)",
    );

    // And the builder as it is.
    status_without(&git, &root, &[]).await;
    assert_never_ran(&marker, "the uploadpack (the builder as it is)");
    let state = git_state(dir_str(&root)).await;
    assert_never_ran(&marker, "the uploadpack (git_state)");
    assert_eq!(state.branch.as_deref(), Some("trunk"));
}

// A hook in `.git/hooks`, and one that `core.hooksPath` in the repository's config points at.
// (A status never runs a hook but `post-index-change`, which `GIT_OPTIONAL_LOCKS=0` keeps from
// being reached; a commit does, so the commit is what shows the builder turns hooks off.)
fn write_hook(dir: &Path, name: &str, marker: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let hook = dir.join(name);
    std::fs::write(
        &hook,
        format!("#!/bin/sh\necho ran >> '{}'\nexit 0\n", sh_path(marker)),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[tokio::test]
async fn a_hook_in_the_repository_is_never_run() {
    if !have_git() {
        return;
    }
    let sandbox = Sandbox::new();
    let root = sandbox.repository("hooks", "", &[("tracked.txt", "one\n")]);
    let git = SafeGit::new();

    // `.git/hooks/pre-commit`
    let marker = sandbox.marker("git-hooks");
    write_hook(&root.join(".git").join("hooks"), "pre-commit", &marker);
    sandbox.git(&root, &["commit", "-q", "--allow-empty", "-m", "plain"]);
    assert_fired_and_clear(&marker, ".git/hooks/pre-commit");
    git.exec(
        dir_str(&root),
        &[],
        &["commit", "-q", "--allow-empty", "-m", "hardened"],
        LIMITS,
    )
    .await
    .expect("the commit itself goes through");
    assert_never_ran(&marker, ".git/hooks/pre-commit");

    // `core.hooksPath` in the repository's config
    let elsewhere = sandbox.path("elsewhere");
    let marker = sandbox.marker("hooks-path");
    write_hook(&elsewhere, "pre-commit", &marker);
    sandbox.git(&root, &["config", "core.hooksPath", &sh_path(&elsewhere)]);
    sandbox.git(&root, &["commit", "-q", "--allow-empty", "-m", "plain"]);
    assert_fired_and_clear(&marker, "the hook core.hooksPath names");
    git.exec(
        dir_str(&root),
        &[],
        &["commit", "-q", "--allow-empty", "-m", "hardened"],
        LIMITS,
    )
    .await
    .expect("the commit itself goes through");
    assert_never_ran(&marker, "the hook core.hooksPath names");
}

// The user's own global config is not the builder's to read: a program it names would run in
// every project. A fake home with a `.gitconfig` that sets a trap stands for it.
#[tokio::test]
async fn the_users_global_config_is_not_read() {
    if !have_git() {
        return;
    }
    let sandbox = Sandbox::new();
    let root = sandbox.repository("global", "", &[("tracked.txt", "one\n")]);
    let home = sandbox.path("home");
    std::fs::create_dir_all(&home).unwrap();
    let marker = sandbox.marker("global");
    std::fs::write(
        home.join(".gitconfig"),
        format!(
            "[core]\n\tfsmonitor = echo ran >> '{}'; echo\n",
            sh_path(&marker)
        ),
    )
    .unwrap();

    // The control: git with that home and no override of the global config.
    let control = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&root)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(control.status.success());
    assert_fired_and_clear(&marker, "the global config's fsmonitor");

    let mut status = SafeGit::new()
        .command(dir_str(&root), &[], &["status", "--porcelain"], LIMITS)
        .unwrap();
    let env = status.options.env.as_mut().unwrap();
    for name in ["HOME", "USERPROFILE"] {
        env.set(name, home.to_string_lossy());
    }
    env.set("XDG_CONFIG_HOME", home.join(".config").to_string_lossy());
    status.exec().await.unwrap();
    assert_never_ran(&marker, "the global config's fsmonitor");
}
