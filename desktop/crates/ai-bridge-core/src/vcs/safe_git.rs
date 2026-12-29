//! The one way the core starts `git` in a project folder (ARCHITECTURE section 5, rule 7).
//!
//! A project is somebody else's folder, and a repository's own config and hooks can name programs
//! for `git` to start: a `core.fsmonitor` command, a `filter.<x>.clean` driver, a git-lfs extension
//! (`lfs.extension.<n>.clean`), a `remote.<n>.uploadpack` that a partial clone's lazy fetch runs, a
//! hook. Patching git option by option was an arms race, so every git process the core starts
//! (`workspaces::git` and the `@` file index today) is built here, and the builder turns the
//! project's say off as a whole instead of guarding the options one by one.
//!
//! What the builder does to a command:
//!
//! * **Finds git the way rule 7 sets.** [`Command`] resolves the bare name `git` on PATH in this
//!   process (`resolve_bare_command`) and starts it with `NoDefaultCurrentDirectoryInExePath=1` on
//!   every `cmd.exe` route, so a `git.bat` in the project is never run.
//! * **Reads only the repository's own config.** `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL`
//!   pointing at an empty file this process owns (never the user's real global config, which is not
//!   read, written or copied). Whatever program the repository's config names is neutralised below,
//!   and no program the user's own config names is left, because the user's config is not read.
//! * **Switches off what could start a program or reach out.** Environment: `GIT_NO_LAZY_FETCH=1`
//!   (a partial clone does not fetch a missing blob), `GIT_ALLOW_PROTOCOL=` (set and empty: no
//!   transport at all, see below), `GIT_OPTIONAL_LOCKS=0` (a status does not take the index lock
//!   the session's own `claude` may be using and does not rewrite the index, so no
//!   `post-index-change` hook runs), `GIT_TERMINAL_PROMPT=0`, empty `GIT_ASKPASS` and `SSH_ASKPASS`.
//!   Command line: `core.fsmonitor=false`, `core.hooksPath` at an empty folder this process owns,
//!   `protocol.allow=never`, empty `core.sshCommand`, `credential.helper` and `diff.external`, and
//!   the global option `--no-pager` (`core.pager=cat` would need a `cat`, which Windows may not
//!   have).
//! * **Allows no transport, whatever the repository's config says.** A lazy fetch that a git
//!   without `GIT_NO_LAZY_FETCH` (older than 2.44, unless the distribution backported it) still
//!   tries would start `remote.<n>.uploadpack`, a program the repository names. The command-line
//!   `protocol.allow=never` is not enough for that: a more specific setting outranks it, and the
//!   repository's own `protocol.file.allow=always` is one. `GIT_ALLOW_PROTOCOL` is checked before
//!   any config-level protocol setting, and set but empty it allows no protocol, so the fetch fails
//!   closed on such a git too. (`protocol.allow=never` stays as a second line.)
//! * **Does not inherit git's own variables from the app.** `GIT_CONFIG_PARAMETERS`,
//!   `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_*`, `GIT_CONFIG_VALUE_*`, `GIT_DIR`, `GIT_WORK_TREE`,
//!   `GIT_EXTERNAL_DIFF`, `GIT_EXEC_PATH` and the like are removed from the child's environment, so
//!   an app started from a shell that sets them neither moves git away from the project nor adds
//!   settings the builder did not choose.
//! * **Blanks every filter driver** a command that reads file contents could run
//!   ([`SafeGit::blanked_filters`]). A tracked file whose stat data changed is read through its
//!   `filter=` driver, which is a program the repository names, and a driver the *system* config
//!   defines (git-lfs) in turn runs what the *repository's* config says (`lfs.extension.*`). So
//!   the `clean`, `smudge`, `process` and `required` settings of every driver `git config
//!   --show-scope --get-regexp` lists are blanked with `-c`, whatever the scope. The listing runs
//!   with the same environment and flags, so it shows the repository's drivers only. When it
//!   fails, or a driver's name holds an `=` (`-c` splits at the first one, so it cannot be spelled),
//!   the real command is not run: the caller answers "unknown".
//! * **Reads line endings as the user's git does** where files are compared with the repository
//!   ([`SafeGit::for_work_tree`]): the one word of the user's config that is taken, because a file
//!   that is CRLF on disk and LF in the repository would otherwise differ in every line.
//!
//! `status` keeps `--ignore-submodules=all` (a submodule's own config, filters included, is never
//! consulted), and every command is bounded in time and output by its [`Limits`].
//!
//! # Accepted costs (ARCHITECTURE section 9.4)
//!
//! * An LFS file whose timestamp changed may be counted as changed (git-lfs is not asked).
//! * A partial clone with missing blobs gives an unknown count.
//! * A repository owned by another account that needs `safe.directory` from the global config is
//!   unknown to the git state, and `git ls-files` is not available for it (the `@` menu then walks
//!   the directory instead).
//! * The user's global ignore file (`core.excludesFile` in their global config) does not apply to
//!   the `@` menu; the repository's own `.gitignore` and `info/exclude` do.
//!
//! The folder the two owned paths live in is made once per run under the system temp folder, with a
//! random name and (on unix) mode 0700, so no other account can put a hook or a config there. It is
//! removed by [`discard_shared_support`] when the services shut down.

use crate::cli::command::{
    Command, CommandError, CommandErrorKind, CommandOptions, CommandResult, RawCommandResult,
};
use crate::cli::env::Env;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// The program name, resolved on PATH per rule 7.
pub const GIT: &str = "git";

/// The keys of a filter driver that make `git` start a program or fail without one.
const FILTER_KEYS: &str = r"^filter\..*\.(clean|smudge|process|required)$";

/// How long the filter listing may run, and how much of it is read (a config with this many drivers
/// is not a config).
const LISTING: Limits = Limits {
    timeout: Duration::from_secs(5),
    max_buffer: 1024 * 1024,
};

/// Names of git's own variables the child must not inherit from the app's environment.
const STRIPPED: [&str; 16] = [
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_SYSTEM",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_EXTERNAL_DIFF",
    "GIT_EXEC_PATH",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_PROXY_COMMAND",
    "GIT_PAGER",
];

/// Families of numbered variables (`GIT_CONFIG_KEY_0`, `GIT_CONFIG_VALUE_0`, ...) stripped too.
const STRIPPED_PREFIXES: [&str; 2] = ["GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_"];

/// How long one git process may run and how much of its output is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub timeout: Duration,
    pub max_buffer: usize,
}

/// Why a command was not started.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    /// The empty config and hooks folder git is pointed at could not be made.
    #[error("the empty settings git is pointed at could not be made: {0}")]
    NoSupport(String),
    /// The filter drivers of the repository could not be listed.
    #[error("the filter drivers of the repository could not be listed: {0}")]
    FiltersNotListed(String),
    /// A driver's name cannot be written as `-c key=value`.
    #[error("a filter driver of the repository has a name that cannot be blanked")]
    FilterNotBlanked,
}

/// A git command that was refused, or ran and failed.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("{0}")]
    Refused(#[from] Refused),
    #[error("{0}")]
    Failed(#[from] CommandError),
}

/// The two paths git is pointed at instead of the user's config and the repository's hooks: an
/// empty file and an empty folder, both inside one folder this process made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Support {
    root: PathBuf,
}

impl Support {
    /// A support folder with a random name inside `base`, private to this account. Fails when the
    /// name is taken (nobody else can have made it) or `base` cannot be written.
    pub fn create_in(base: &Path) -> io::Result<Self> {
        let root = base.join(format!("ai-bridge-git-{}", uuid::Uuid::new_v4().simple()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut folder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            folder.mode(0o700);
        }
        folder.create(&root)?;
        let support = Self { root };
        std::fs::File::create(support.empty_config())?;
        std::fs::create_dir(support.empty_hooks())?;
        Ok(support)
    }

    /// A support whose folder is `root`, as it is (tests describe the command line with a folder
    /// that does not exist).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The zero-length file `GIT_CONFIG_GLOBAL` names.
    pub fn empty_config(&self) -> PathBuf {
        self.root.join("empty.gitconfig")
    }

    /// The empty folder `core.hooksPath` names.
    pub fn empty_hooks(&self) -> PathBuf {
        self.root.join("hooks")
    }

    fn intact(&self) -> bool {
        self.empty_hooks().is_dir()
            && std::fs::metadata(self.empty_config())
                .is_ok_and(|meta| meta.is_file() && meta.len() == 0)
    }
}

static SHARED: Mutex<Option<Support>> = Mutex::new(None);

/// The support in `slot` when it is still intact, else a new one in `base` (which replaces it).
fn support_in(slot: &Mutex<Option<Support>>, base: &Path) -> io::Result<Support> {
    let mut slot = slot.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(support) = slot.as_ref().filter(|support| support.intact()) {
        return Ok(support.clone());
    }
    let support = Support::create_in(base)?;
    *slot = Some(support.clone());
    Ok(support)
}

/// Remove the support in `slot`, folder and all.
fn discard_support(slot: &Mutex<Option<Support>>) {
    let taken = slot.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(support) = taken {
        let _ = std::fs::remove_dir_all(&support.root);
    }
}

/// This run's support folder, made on first use (or again if it was removed).
fn shared_support() -> io::Result<Support> {
    #[cfg(test)]
    discard_at_exit();
    support_in(&SHARED, &std::env::temp_dir())
}

/// Test hook: remove this process's support folder when the process exits. The unit tests of this
/// crate run in one process, many of them reach git through the services' own calls, and the process
/// has no shutdown: a test that discards the folder is followed by another that makes it again, so
/// the last one stayed in the temp folder after every run. The C runtime runs the handler at exit.
#[cfg(test)]
fn discard_at_exit() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        extern "C" fn at_exit() {
            discard_shared_support();
        }
        extern "C" {
            fn atexit(callback: extern "C" fn()) -> i32;
        }
        // SAFETY: `atexit` is the C runtime's, and `at_exit` has the signature it takes and only
        // touches a static of this module.
        unsafe {
            atexit(at_exit);
        }
    });
}

/// Remove this run's support folder (the services call it when they shut down). The next git
/// command makes a new one; one that is running right now sees an empty config and no hooks, which
/// is what the folder held.
pub fn discard_shared_support() {
    discard_support(&SHARED);
}

/// Starts `git` with a project as its working directory, safely (see the module comment).
#[derive(Debug, Clone)]
pub struct SafeGit {
    program: String,
    support: Option<Support>,
}

impl Default for SafeGit {
    fn default() -> Self {
        Self::new()
    }
}

impl SafeGit {
    pub fn new() -> Self {
        Self::with_program(GIT)
    }

    /// Another program name (tests name one that is not installed).
    pub fn with_program(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            support: None,
        }
    }

    /// Point git at `support` instead of this run's shared one.
    pub fn with_support(mut self, support: Support) -> Self {
        self.support = Some(support);
        self
    }

    fn support(&self) -> Result<Support, Refused> {
        match &self.support {
            Some(support) => Ok(support.clone()),
            None => shared_support().map_err(|error| Refused::NoSupport(error.to_string())),
        }
    }

    /// THE builder: `git <args>` in `working_dir` under the environment and command-line settings
    /// of the module comment. `config` is a list of further `key=value` settings, each given as
    /// `-c` ahead of the subcommand (the filter blanks of [`Self::blanked_filters`], a caller's
    /// `core.quotepath=false`).
    pub fn command(
        &self,
        working_dir: &str,
        config: &[String],
        args: &[&str],
        limits: Limits,
    ) -> Result<Command, Refused> {
        let support = self.support()?;
        Ok(build_command(
            &self.program,
            &support,
            &Env::from_process(),
            working_dir,
            config,
            args,
            limits,
        ))
    }

    /// [`Self::command`], run.
    pub async fn exec(
        &self,
        working_dir: &str,
        config: &[String],
        args: &[&str],
        limits: Limits,
    ) -> Result<CommandResult, GitError> {
        let command = self.command(working_dir, config, args, limits)?;
        Ok(command.exec().await?)
    }

    /// Run a Git command whose stdout carries exact bytes (for example `-z` path lists).
    pub async fn exec_raw(
        &self,
        working_dir: &str,
        config: &[String],
        args: &[&str],
        limits: Limits,
    ) -> Result<RawCommandResult, GitError> {
        let command = self.command(working_dir, config, args, limits)?;
        Ok(command.exec_raw().await?)
    }

    /// [`Self::exec_raw`] with further variables for this one command and bytes on its stdin. The
    /// workspace snapshots name their private index and object store this way; a variable given
    /// here is not removed again by the stripping of what the app itself inherited.
    pub async fn exec_with(
        &self,
        working_dir: &str,
        variables: &[(&str, String)],
        args: &[&str],
        limits: Limits,
        input: Option<Vec<u8>>,
    ) -> Result<RawCommandResult, GitError> {
        let mut command = self.command(working_dir, &[], args, limits)?;
        let mut env = command.options.env.take().unwrap_or_default();
        for (name, value) in variables {
            env.set(*name, value.clone());
        }
        command.options.env = Some(env);
        command.options.env_remove.retain(|name| {
            !variables
                .iter()
                .any(|(given, _)| name.eq_ignore_ascii_case(given))
        });
        command.options.input = input;
        Ok(command.exec_raw().await?)
    }

    /// The `-c` settings that turn every filter driver of the repository in `working_dir` into one
    /// that does nothing and may not fail. `Err` when they cannot be had: the real command must not
    /// run then.
    pub async fn blanked_filters(&self, working_dir: &str) -> Result<Vec<String>, Refused> {
        let listing = self
            .command(
                working_dir,
                &[],
                &["config", "-z", "--show-scope", "--get-regexp", FILTER_KEYS],
                LISTING,
            )?
            .exec()
            .await;
        blanks_from_listing(listing)
    }

    /// [`Self::blanked_filters`] for a command that compares the files on disk with the repository,
    /// stores them in it or writes them from it, together with how the user's own git treats line
    /// endings (`core.autocrlf`). Git for Windows sets it in the system config, which this git does
    /// not read: without it a file that has CRLF on disk and LF in the repository counts as changed
    /// in every line once one line of it is edited, and is stored so by `git add`.
    pub async fn for_work_tree(&self, working_dir: &str) -> Result<Vec<String>, Refused> {
        let (blanks, endings) = tokio::join!(
            self.blanked_filters(working_dir),
            line_endings(&self.program, working_dir, None)
        );
        let mut settings = blanks?;
        settings.extend(endings);
        Ok(settings)
    }
}

/// The user's own `core.autocrlf` in `working_dir` as a setting, or nothing when they have none.
/// Asked of the user's own git (`git config` starts no program); only its three words are taken.
async fn line_endings(program: &str, working_dir: &str, env: Option<Env>) -> Option<String> {
    let done = Command::new(
        program,
        ["config", "--get", "core.autocrlf"]
            .map(str::to_owned)
            .to_vec(),
    )
    .with_options(CommandOptions {
        cwd: Some(PathBuf::from(working_dir)),
        timeout: Some(LISTING.timeout),
        max_buffer: Some(LISTING.max_buffer),
        env,
        ..CommandOptions::default()
    })
    .exec()
    .await
    .ok()?;
    let value = done.stdout.trim().to_ascii_lowercase();
    matches!(value.as_str(), "true" | "false" | "input").then(|| format!("core.autocrlf={value}"))
}

/// `-c` arguments for a command of the user's own git (their config, credentials and network) that
/// writes files somebody else is the author of, as the review of a pull request does: no hook and
/// no file monitor runs. A hooks folder named relative to the work tree (`core.hooksPath=.husky`)
/// would otherwise be the author's own.
pub fn without_hooks() -> Result<Vec<String>, Refused> {
    let support = shared_support().map_err(|error| Refused::NoSupport(error.to_string()))?;
    Ok(as_arguments(vec![
        format!("core.hooksPath={}", support.empty_hooks().display()),
        "core.fsmonitor=false".to_owned(),
    ]))
}

/// The same for a command that checks files out: no filter driver runs either, because the files'
/// own `.gitattributes` chooses it. The drivers are the ones git knows in `working_dir`, the user's
/// own config included. `Err` when they cannot be listed: the command must not run then.
pub async fn without_programs(working_dir: &Path) -> Result<Vec<String>, Refused> {
    let mut args = without_hooks()?;
    let listing = Command::new(
        GIT,
        ["config", "-z", "--show-scope", "--get-regexp", FILTER_KEYS]
            .map(str::to_owned)
            .to_vec(),
    )
    .with_options(CommandOptions {
        cwd: Some(working_dir.to_owned()),
        timeout: Some(LISTING.timeout),
        max_buffer: Some(LISTING.max_buffer),
        ..CommandOptions::default()
    })
    .exec()
    .await;
    args.extend(as_arguments(blanks_from_listing(listing)?));
    Ok(args)
}

fn as_arguments(settings: Vec<String>) -> Vec<String> {
    settings
        .into_iter()
        .flat_map(|setting| ["-c".to_owned(), setting])
        .collect()
}

/// The command [`SafeGit::command`] builds, for the support folder and the inherited environment
/// it is given.
fn build_command(
    program: &str,
    support: &Support,
    inherited: &Env,
    working_dir: &str,
    config: &[String],
    args: &[&str],
    limits: Limits,
) -> Command {
    let mut argv: Vec<String> = vec!["--no-pager".to_owned()];
    for setting in fixed_settings(support).iter().chain(config) {
        argv.push("-c".to_owned());
        argv.push(setting.clone());
    }
    argv.extend(args.iter().map(|arg| (*arg).to_owned()));
    Command::new(program, argv).with_options(CommandOptions {
        cwd: Some(PathBuf::from(working_dir)),
        timeout: Some(limits.timeout),
        max_buffer: Some(limits.max_buffer),
        env: Some(guard_env(support)),
        env_remove: inherited_to_strip(inherited),
        ..CommandOptions::default()
    })
}

/// The `-c` settings every command carries.
fn fixed_settings(support: &Support) -> Vec<String> {
    vec![
        "core.fsmonitor=false".to_owned(),
        format!("core.hooksPath={}", support.empty_hooks().display()),
        "protocol.allow=never".to_owned(),
        "core.sshCommand=".to_owned(),
        "credential.helper=".to_owned(),
        "diff.external=".to_owned(),
        "log.showSignature=false".to_owned(),
        "gpg.program=".to_owned(),
        "gpg.ssh.program=".to_owned(),
        "gpg.x509.program=".to_owned(),
    ]
}

/// The variables every command gets.
fn guard_env(support: &Support) -> Env {
    Env::new()
        // Set and empty: no transport is allowed, and no config-level protocol setting (the
        // repository's own `protocol.file.allow=always`) can re-allow one.
        .with("GIT_ALLOW_PROTOCOL", "")
        .with("GIT_CONFIG_NOSYSTEM", "1")
        .with(
            "GIT_CONFIG_GLOBAL",
            support.empty_config().to_string_lossy().into_owned(),
        )
        .with("GIT_NO_LAZY_FETCH", "1")
        .with("GIT_OPTIONAL_LOCKS", "0")
        .with("GIT_TERMINAL_PROMPT", "0")
        .with("GIT_ASKPASS", "")
        .with("SSH_ASKPASS", "")
}

/// The names in `inherited` that git must not see. (Names are case-insensitive on Windows.)
fn inherited_to_strip(inherited: &Env) -> Vec<String> {
    let fold = |name: &str| {
        if cfg!(windows) {
            name.to_ascii_uppercase()
        } else {
            name.to_owned()
        }
    };
    let mut names: Vec<String> = inherited
        .iter()
        .map(|(name, _)| name)
        .filter(|name| {
            let folded = fold(name);
            STRIPPED.contains(&folded.as_str())
                || STRIPPED_PREFIXES
                    .iter()
                    .any(|prefix| folded.starts_with(prefix))
        })
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// The filter drivers a listing (`git config -z --show-scope --get-regexp`: entries of `scope NUL
/// key LF value NUL`) names, whatever their scope. `None` when one of them cannot be named on a
/// command line (`-c` splits at the first `=`, so a driver whose name holds one cannot be blanked).
fn driver_names(listing: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut parts = listing.split('\0');
    while let Some(scope) = parts.next() {
        let Some(entry) = parts.next() else {
            // The text ends after the last NUL, so what is left is the empty tail.
            return scope.is_empty().then_some(names);
        };
        let key = entry.split('\n').next().unwrap_or_default();
        let Some(rest) = key
            .get(.."filter.".len())
            .filter(|prefix| prefix.eq_ignore_ascii_case("filter."))
            .map(|_| &key["filter.".len()..])
        else {
            continue;
        };
        let Some((name, variable)) = rest.rsplit_once('.') else {
            continue;
        };
        let known = ["clean", "smudge", "process", "required"]
            .iter()
            .any(|known| variable.eq_ignore_ascii_case(known));
        if !known || name.is_empty() {
            continue;
        }
        if name.contains('=') {
            return None;
        }
        names.insert(name.to_owned());
    }
    Some(names)
}

/// The `-c` settings that turn each of `names` into a driver that does nothing and may not fail.
fn blanked(names: &BTreeSet<String>) -> Vec<String> {
    let mut settings = Vec::with_capacity(names.len() * 4);
    for name in names {
        for variable in ["clean", "smudge", "process"] {
            settings.push(format!("filter.{name}.{variable}="));
        }
        settings.push(format!("filter.{name}.required=false"));
    }
    settings
}

/// The blanking settings for a listing, or the reason there are none: the listing failed, ran out
/// of time or was too long, or a driver cannot be blanked. A listing with no match is not a
/// failure (`git config` exits 1 and prints nothing).
fn blanks_from_listing(
    listing: Result<CommandResult, CommandError>,
) -> Result<Vec<String>, Refused> {
    let text = match listing {
        Ok(done) => done.stdout,
        Err(error)
            if matches!(error.kind, CommandErrorKind::Exited(Some(1)))
                && error.stdout.trim().is_empty() =>
        {
            String::new()
        }
        Err(error) => {
            let reason = error.kind.to_string();
            tracing::warn!(
                "git: the filter drivers of a project could not be listed ({reason}); the command is not run"
            );
            return Err(Refused::FiltersNotListed(reason));
        }
    };
    match driver_names(&text) {
        Some(names) => Ok(blanked(&names)),
        None => {
            tracing::warn!(
                "git: a filter driver of a project has a name that cannot be blanked; the command is not run"
            );
            Err(Refused::FilterNotBlanked)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        timeout: Duration::from_secs(7),
        max_buffer: 4096,
    };

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn support() -> Support {
        Support::at(PathBuf::from("support-root"))
    }

    #[test]
    fn fixed_settings_disable_signature_and_gpg_programs() {
        let settings = fixed_settings(&support()).join(" ");
        assert!(settings.contains("log.showSignature=false"));
        assert!(settings.contains("gpg.program="));
        assert!(settings.contains("gpg.ssh.program="));
        assert!(settings.contains("gpg.x509.program="));
        assert!(settings.contains("diff.external="));
    }

    // The exact command line and environment of a command, so a change to either is a decision
    // somebody reads (every flag here closes a way for a project to start a program).
    #[test]
    fn the_command_line_and_the_environment_are_exactly_these() {
        let support = support();
        let hooks = support.empty_hooks().display().to_string();
        let global = support.empty_config().display().to_string();
        let command = build_command(
            "git",
            &support,
            &Env::new(),
            "the-project",
            &words(&["core.quotepath=false", "filter.x.clean="]),
            &["status", "--porcelain", "--ignore-submodules=all"],
            LIMITS,
        );
        assert_eq!(command.bin, "git");
        assert_eq!(
            command.args,
            [
                "--no-pager",
                "-c",
                "core.fsmonitor=false",
                "-c",
                &format!("core.hooksPath={hooks}"),
                "-c",
                "protocol.allow=never",
                "-c",
                "core.sshCommand=",
                "-c",
                "credential.helper=",
                "-c",
                "diff.external=",
                "-c",
                "log.showSignature=false",
                "-c",
                "gpg.program=",
                "-c",
                "gpg.ssh.program=",
                "-c",
                "gpg.x509.program=",
                "-c",
                "core.quotepath=false",
                "-c",
                "filter.x.clean=",
                "status",
                "--porcelain",
                "--ignore-submodules=all",
            ]
        );
        let options = &command.options;
        assert_eq!(options.cwd, Some(PathBuf::from("the-project")));
        assert_eq!(options.timeout, Some(Duration::from_secs(7)));
        assert_eq!(options.max_buffer, Some(4096));
        assert_eq!(options.shell, crate::cli::command::ShellKind::Direct);
        let env = options.env.as_ref().expect("an environment");
        assert_eq!(
            env.iter().collect::<Vec<_>>(),
            [
                ("GIT_ALLOW_PROTOCOL", ""),
                ("GIT_ASKPASS", ""),
                ("GIT_CONFIG_GLOBAL", global.as_str()),
                ("GIT_CONFIG_NOSYSTEM", "1"),
                ("GIT_NO_LAZY_FETCH", "1"),
                ("GIT_OPTIONAL_LOCKS", "0"),
                ("GIT_TERMINAL_PROMPT", "0"),
                ("SSH_ASKPASS", ""),
            ]
        );
        assert!(options.env_remove.is_empty(), "nothing inherited to strip");
    }

    #[test]
    fn git_variables_of_the_apps_own_environment_are_stripped_and_nothing_else() {
        let mut inherited = Env::new()
            .with("PATH", "/usr/bin")
            .with("HOME", "/home/me")
            .with("GIT_AUTHOR_NAME", "Somebody")
            .with("GIT_TRACE", "1")
            .with("GIT_CONFIG_KEYS", "not a numbered key")
            .with("GITHUB_TOKEN", "x");
        for name in STRIPPED {
            inherited.set(name, "set by the app's shell");
        }
        for name in [
            "GIT_CONFIG_KEY_0",
            "GIT_CONFIG_VALUE_0",
            "GIT_CONFIG_KEY_12",
        ] {
            inherited.set(name, "set by the app's shell");
        }
        let mut expected: Vec<String> = STRIPPED.iter().map(|s| (*s).to_owned()).collect();
        expected.extend(words(&[
            "GIT_CONFIG_KEY_0",
            "GIT_CONFIG_KEY_12",
            "GIT_CONFIG_VALUE_0",
        ]));
        expected.sort();
        let stripped = inherited_to_strip(&inherited);
        assert_eq!(stripped, expected);
        // The ones the decision names are in the list.
        for name in [
            "GIT_CONFIG_PARAMETERS",
            "GIT_CONFIG_COUNT",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_EXTERNAL_DIFF",
            "GIT_EXEC_PATH",
        ] {
            assert!(stripped.iter().any(|s| s == name), "{name}");
        }
        // And it travels with the command.
        let command = build_command("git", &support(), &inherited, "p", &[], &["status"], LIMITS);
        assert_eq!(command.options.env_remove, expected);
    }

    #[cfg(windows)]
    #[test]
    fn windows_strips_a_git_variable_whatever_its_case() {
        let inherited = Env::new()
            .with("Git_Dir", "x")
            .with("git_config_key_3", "y");
        assert_eq!(
            inherited_to_strip(&inherited),
            ["Git_Dir", "git_config_key_3"]
        );
    }

    fn names(listing: &str) -> Vec<String> {
        driver_names(listing)
            .expect("every name can be blanked")
            .into_iter()
            .collect()
    }

    // The scope does not matter: a driver the system config defines (git-lfs) runs what the
    // repository's own config says, so every driver the listing shows is blanked.
    #[test]
    fn every_driver_the_listing_shows_is_named_whatever_its_scope() {
        let listing = concat!(
            "system\0filter.lfs.clean\ngit-lfs clean -- %f\0",
            "system\0filter.lfs.required\ntrue\0",
            "global\0filter.mine.smudge\nmy-tool\0",
            "command\0filter.cli.process\nsomething\0",
            "local\0filter.x.clean\necho hi\0",
            "local\0filter.x.smudge\ncat\0",
            "worktree\0filter.w.process\nrunner\0",
            "local\0filter.r.required\ntrue\0",
            "future\0filter.f.clean\ncmd\0",
        );
        assert_eq!(names(listing), ["cli", "f", "lfs", "mine", "r", "w", "x"]);
    }

    #[test]
    fn a_driver_name_may_hold_dots_and_a_value_may_hold_line_breaks() {
        let listing = concat!(
            "local\0filter.a.b.clean\nline one\nglobal\tfilter.c.clean\0",
            "global\0filter.g.clean\nvalue\0",
        );
        assert_eq!(names(listing), ["a.b", "g"]);
    }

    #[test]
    fn a_key_that_is_not_a_driver_setting_is_left_alone() {
        assert_eq!(
            names("local\0filter.x.other\nv\0local\0filter.clean\nv\0local\0core.clean\nv\0"),
            Vec::<String>::new()
        );
        assert_eq!(names(""), Vec::<String>::new());
    }

    #[test]
    fn a_name_with_an_equals_sign_cannot_be_blanked_in_any_scope() {
        assert_eq!(driver_names("local\0filter.a=b.clean\ncmd\0"), None);
        assert_eq!(driver_names("system\0filter.a=b.clean\ncmd\0"), None);
    }

    #[test]
    fn each_driver_is_blanked_in_four_settings() {
        let drivers = BTreeSet::from(["x".to_owned(), "y z".to_owned()]);
        assert_eq!(
            blanked(&drivers),
            [
                "filter.x.clean=",
                "filter.x.smudge=",
                "filter.x.process=",
                "filter.x.required=false",
                "filter.y z.clean=",
                "filter.y z.smudge=",
                "filter.y z.process=",
                "filter.y z.required=false",
            ]
        );
    }

    fn failed(kind: CommandErrorKind, stdout: &str) -> Result<CommandResult, CommandError> {
        Err(CommandError {
            kind,
            stdout: stdout.to_owned(),
            stderr: String::new(),
        })
    }

    // When the drivers cannot be listed the real command does not run: it would be unguarded.
    #[test]
    fn a_listing_that_failed_means_the_command_is_refused() {
        for kind in [
            CommandErrorKind::Exited(Some(129)),
            CommandErrorKind::Exited(Some(128)),
            CommandErrorKind::Exited(None),
            CommandErrorKind::TimedOut,
            CommandErrorKind::OutputTooLarge,
            CommandErrorKind::Spawn(io::Error::other("no git")),
        ] {
            let label = format!("{kind:?}");
            assert!(
                matches!(
                    blanks_from_listing(failed(kind, "")),
                    Err(Refused::FiltersNotListed(_))
                ),
                "{label}"
            );
        }
        // Exit 1 is "no such key", but only when it printed nothing.
        assert!(matches!(
            blanks_from_listing(failed(CommandErrorKind::Exited(Some(1)), "local\0")),
            Err(Refused::FiltersNotListed(_))
        ));
        assert!(matches!(
            blanks_from_listing(Ok(CommandResult {
                stdout: "local\0filter.a=b.clean\ncmd\0".to_owned(),
                stderr: String::new(),
            })),
            Err(Refused::FilterNotBlanked)
        ));
    }

    #[test]
    fn a_listing_with_no_match_blanks_nothing_and_a_match_is_four_settings_a_driver() {
        assert_eq!(
            blanks_from_listing(failed(CommandErrorKind::Exited(Some(1)), "")).unwrap(),
            Vec::<String>::new()
        );
        let listing = Ok(CommandResult {
            stdout: "system\0filter.lfs.clean\nx\0local\0filter.evil.clean\nrm -rf\0".to_owned(),
            stderr: String::new(),
        });
        assert_eq!(
            blanks_from_listing(listing).unwrap(),
            [
                "filter.evil.clean=",
                "filter.evil.smudge=",
                "filter.evil.process=",
                "filter.evil.required=false",
                "filter.lfs.clean=",
                "filter.lfs.smudge=",
                "filter.lfs.process=",
                "filter.lfs.required=false",
            ]
        );
    }

    #[test]
    fn the_support_is_an_empty_file_and_an_empty_folder_in_a_private_folder() {
        let base = tempfile::tempdir().unwrap();
        let first = Support::create_in(base.path()).unwrap();
        let second = Support::create_in(base.path()).unwrap();
        assert_ne!(first, second, "a random name each time");
        assert!(first.intact());
        assert_eq!(std::fs::metadata(first.empty_config()).unwrap().len(), 0);
        assert_eq!(std::fs::read_dir(first.empty_hooks()).unwrap().count(), 0);
        assert!(first.empty_config().starts_with(base.path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first.root).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        std::fs::remove_dir_all(&first.root).unwrap();
        assert!(!first.intact());
    }

    #[test]
    fn the_support_is_made_again_after_it_was_discarded() {
        let base = tempfile::tempdir().unwrap();
        let slot = Mutex::new(None);
        let first = support_in(&slot, base.path()).unwrap();
        assert!(first.intact());
        assert_eq!(
            support_in(&slot, base.path()).unwrap(),
            first,
            "one folder a run"
        );
        discard_support(&slot);
        assert!(!first.intact());
        let second = support_in(&slot, base.path()).unwrap();
        assert_ne!(first, second);
        assert!(second.intact());
        // A folder somebody removed from under the run is made again too.
        std::fs::remove_dir_all(&second.root).unwrap();
        let third = support_in(&slot, base.path()).unwrap();
        assert_ne!(second, third);
        assert!(third.intact());
        // The run's own slot makes its folder in the system temp folder.
        let shared = shared_support().unwrap();
        assert!(shared.empty_config().starts_with(std::env::temp_dir()));
    }

    // A file that is CRLF on disk and LF in the repository, as Git for Windows writes it: the
    // user's git knows, and the safe one is told, so one edited line is one changed line.
    #[tokio::test]
    async fn line_ends_are_read_as_the_users_git_reads_them() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("users.gitconfig");
        std::fs::write(&config, "[core]\n\tautocrlf = true\n").unwrap();
        let root = folder.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let working_dir = root.to_str().unwrap();
        let own = Env::new()
            .with("GIT_CONFIG_NOSYSTEM", "1")
            .with("GIT_CONFIG_GLOBAL", config.to_string_lossy().into_owned());
        std::fs::write(root.join("a.txt"), "one\r\ntwo\r\nthree\r\n").unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "a.txt"],
            vec![
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.invalid",
                "commit",
                "-qm",
                "a",
            ],
        ] {
            Command::new(GIT, args.into_iter().map(str::to_owned).collect())
                .with_options(CommandOptions {
                    cwd: Some(root.clone()),
                    env: Some(own.clone()),
                    ..CommandOptions::default()
                })
                .exec()
                .await
                .unwrap();
        }
        std::fs::write(root.join("a.txt"), "one\r\n2\r\nthree\r\n").unwrap();
        let setting = line_endings(GIT, working_dir, Some(own)).await;
        assert_eq!(setting.as_deref(), Some("core.autocrlf=true"));
        let git = SafeGit::new();
        let counted = |settings: Vec<String>| {
            let git = git.clone();
            async move {
                git.exec(working_dir, &settings, &["diff", "--numstat"], LIMITS)
                    .await
                    .unwrap()
                    .stdout
            }
        };
        assert_eq!(
            counted(setting.into_iter().collect()).await,
            "1\t1\ta.txt\n"
        );
        assert_eq!(counted(vec![]).await, "3\t3\ta.txt\n");
    }

    // A `git` that is not installed is a failed command, not a panic.
    #[tokio::test]
    async fn a_git_that_is_not_installed_fails_the_command() {
        let folder = tempfile::tempdir().unwrap();
        let support = Support::create_in(folder.path()).unwrap();
        let git = SafeGit::with_program("ai-bridge-no-such-git").with_support(support);
        let working_dir = folder.path().to_str().unwrap();
        let error = git
            .exec(working_dir, &[], &["status"], LIMITS)
            .await
            .unwrap_err();
        // (Windows runs the name through `cmd.exe`, which says "not found" with an exit code.)
        assert!(matches!(error, GitError::Failed(_)), "{error:?}");
        assert!(matches!(
            git.blanked_filters(working_dir).await,
            Err(Refused::FiltersNotListed(_))
        ));
    }
}
