//! AI Bridge's in-process model/tool loop. External agent adapters remain independent.
mod apply;
pub mod assist;
pub mod canvas;
mod chat_search;
pub mod checkpoints;
pub mod commands;
pub mod compaction;
pub mod config;
pub mod context_parts;
pub mod delegation;
pub mod draft;
mod early_steps;
mod early_stop;
mod folder_notice;
mod fork;
pub mod formatter;
pub(crate) mod frontmatter;
pub mod goal;
pub mod grant_key;
pub mod headless;
pub mod hooks;
pub mod identity;
mod idle_compaction;
mod image_limit;
pub(crate) use image_limit::check_image_sizes;
pub mod agents;
#[cfg(test)]
mod integration_tests;
#[cfg(test)]
mod live_eval_tests;
pub mod mcp;
pub mod memory;
mod merge;
mod monitor;
mod new_chat;
pub mod pack;
mod permission_rules;
mod plan_file;
pub mod plugins;
mod policy;
pub mod processes;
pub mod prompt;
mod prompt_suggestion;
pub mod provider;
pub mod provider_oauth;
mod question;
pub mod queue_file;
mod rate_gate;
mod read_batch;
pub(crate) mod read_deny;
mod repeat_guard;
mod revert;
pub(crate) mod sandbox;
pub(crate) mod search;
pub(crate) mod secrets;
pub mod simulate;
pub mod skills;
pub mod store;
pub mod system_prompt;
mod task_plan;
pub mod teams;
mod title;
mod tool_approvals;
pub mod tool_groups;
pub mod tools;
pub mod transcription;
pub(crate) mod transfer;
mod turn_recovery;
pub(crate) use turn_recovery::Patience;
mod turn_trace;
pub(crate) mod usage_report;
mod user_files;
pub mod web_search;
mod withdraw;
pub use idle_compaction::IdleCompactor;
pub use withdraw::Withdrawal;
mod workspace;
pub mod worktrees;
use crate::{
    protocol::MessageType,
    sessions::{continue_prompts::OUTPUT_CONTINUE_PROMPT, LiveProcess, LiveSessions},
    tasks::{Outcome, RuntimeTasks},
    Paths,
};
use base64::Engine as _;
use mcp::ResourceRoute;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::oneshot;
use tools::{files, PreparedTool, ToolContext, ToolExecutor};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
/// The turn's own cancel check after a hook: a hook that was stopped must never be followed by the
/// action it guards. The loop's other cancel checks use the same message and path.
/// How often a turn that waits for the disk looks again.
const JOURNAL_WAIT: std::time::Duration = std::time::Duration::from_millis(100);
/// How long a stopped turn still gives a refusing disk to take its last records.
const JOURNAL_GRACE: std::time::Duration = std::time::Duration::from_secs(2);
/// The replies in a row that only worked the screen before the next one is asked for at low effort.
const SCREEN_REPLIES_BEFORE_LOW_EFFORT: u32 = 2;

/// How long a restart of the core waits for the turns it interrupted to end before turns may start
/// again. Stop ends a turn at its next boundary; its journal gets [`JOURNAL_GRACE`] on top.
const RESTART_RUNS_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Wait until every record is on disk, or until the turn is stopped (`false`). An action changes
/// nothing before the journal holds its intent on disk, and what reads the journal file back (a
/// summary, a child's seed) reads all of it.
async fn journal_saved(run: &Run, journal: &Mutex<store::Journal>) -> bool {
    journal_saved_until(&run.cancel, journal).await
}

/// [`journal_saved`] for work with a stop of its own rather than a turn's (a summary the user asked
/// for).
async fn journal_saved_until(cancel: &AtomicBool, journal: &Mutex<store::Journal>) -> bool {
    loop {
        if lock(journal).retry() {
            return true;
        }
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        tokio::time::sleep(JOURNAL_WAIT).await;
    }
}

/// The end of a turn waits for the disk too, so that nothing it said stays only in memory. A stopped
/// turn does not wait long: what is still held goes to a file of its own when the journal closes.
/// `grace` is what is left of that wait, shared by the waits of one ending; `true` when nothing is
/// held any more.
async fn journal_settled(
    cancel: &AtomicBool,
    journal: &Mutex<store::Journal>,
    grace: &mut std::time::Duration,
) -> bool {
    while !lock(journal).retry() {
        if cancel.load(Ordering::SeqCst) {
            if grace.is_zero() {
                return false;
            }
            *grace = grace.saturating_sub(JOURNAL_WAIT);
        }
        tokio::time::sleep(JOURNAL_WAIT).await;
    }
    true
}

/// Whether this chat was already told this notice: each is said once per chat.
fn noticed(journal: &Mutex<store::Journal>, message: &str) -> bool {
    lock(journal)
        .of_kind("hook_notice")
        .any(|record| record["event"]["message"] == message)
}

/// The queue file keeps its copy of a message until the `turn_started` record that holds the
/// message's text and attachments is on disk; then the limiter is told, and the queue lets go. While
/// the journal waits for a refusing disk, the queue's keeper takes the copy over and keeps it until the
/// journal says where the record went (on disk, set aside for the next open, or lost), so a Stop or a
/// restart of the core that ends the turn meanwhile neither takes it out of the file nor holds a
/// message the conversation already has. Without a keeper, this looks again until the record is saved
/// or the journal is closed.
fn hand_over_message(
    keeper: Option<Arc<queue_file::QueueKeeper>>,
    turn: &Turn,
    run: &Run,
    journal: &Arc<Mutex<store::Journal>>,
) {
    if run.child.is_some() {
        return;
    }
    let session = turn.session_id.as_str();
    let started = {
        let journal = lock(journal);
        let started = journal
            .of_kind("turn_started")
            .rev()
            .find(|record| record["runId"] == run.id.as_str())
            .and_then(|record| record["seq"].as_u64())
            .filter(|_| journal.holding());
        started
    };
    let Some(started) = started else {
        run.limiter.message_journaled(session, &run.task_id);
        return;
    };
    if let Some(keeper) = keeper
        .filter(|keeper| keeper.keep_until_saved(&turn.working_dir, session, &turn.message_id))
    {
        run.limiter.message_journaled(session, &run.task_id);
        let (keeper, session, id) = (
            Arc::downgrade(&keeper),
            session.to_owned(),
            turn.message_id.clone(),
        );
        lock(journal).when_saved(
            started,
            Box::new(move |on_disk| {
                if let Some(keeper) = keeper.upgrade() {
                    keeper.saved(&session, &id, on_disk);
                }
            }),
        );
        return;
    }
    let (limiter, task, session) = (run.limiter.clone(), run.task_id.clone(), session.to_owned());
    let journal = Arc::downgrade(journal);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(JOURNAL_WAIT).await;
            let Some(journal) = journal.upgrade() else {
                return;
            };
            // The turn's journal watch retries; this only looks.
            if !lock(&journal).holding() {
                limiter.message_journaled(&session, &task);
                return;
            }
        }
    });
}

/// Why an approved action must not run any more, for the model to read. Its card was answered for a
/// mode and for folders that are not the ones in force now; nothing ran.
fn stale_approval(moved_to_plan: bool, roots: &[PathBuf]) -> Option<Value> {
    if moved_to_plan {
        return Some(json!({
            "error": "This approved action did not run: the chat moved to plan mode while its card was open, and plan mode does not allow it. Nothing changed. Continue read-only, or ask the user to leave plan mode.",
            "mode": "plan",
        }));
    }
    match tools::paths::canonical_roots(roots) {
        Ok(current) if current == roots => None,
        Ok(current) => Some(json!({
            "error": "This approved action did not run: a workspace folder resolves to another place than when its card was raised. Nothing changed. Check the folders below and propose the action again if it still applies.",
            "approvedRoots": roots,
            "currentRoots": current,
        })),
        Err(error) => Some(json!({
            "error": format!("This approved action did not run: a workspace folder cannot be reached any more ({error}). Nothing changed. Check that the folder is there before trying again."),
            "approvedRoots": roots,
        })),
    }
}

/// Tells a chat's windows while its journal waits for the disk, and keeps trying while nothing else
/// writes. A turn that waits for a provider writes nothing, and the disk may come back meanwhile.
struct JournalWatch {
    task: tokio::task::JoinHandle<()>,
    shown: Arc<AtomicBool>,
    sessions: Arc<LiveSessions>,
    session: String,
}
/// Below this much free space on the disk that holds a chat, its windows are told while it works,
/// before the disk refuses a write.
const LOW_SPACE: u64 = 1024 * 1024 * 1024;

/// Little room is left on the disk that holds a chat: what is free, and how large its journal is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LowSpace {
    free: u64,
    journal: u64,
}

/// `Some` while less than [`LOW_SPACE`] is free. A disk the system cannot measure says nothing.
fn low_space(free: Option<u64>, journal: u64) -> Option<LowSpace> {
    free.filter(|free| *free < LOW_SPACE)
        .map(|free| LowSpace { free, journal })
}

/// The free space of the disk that holds the chat folder `dir`, and the size of its journal.
fn look_at_space(dir: &std::path::Path) -> Option<LowSpace> {
    let journal = std::fs::metadata(dir.join("journal.jsonl")).map_or(0, |meta| meta.len());
    low_space(crate::files::free_space(dir), journal)
}

/// `stopped`: the work that was writing ended while records still wait (Stop's grace ran out); they
/// go to a file of their own when the journal closes, and the next open takes them back. `low`: the
/// disk is nearly full, said before it refuses anything.
fn journal_status_payload(
    session: &str,
    status: Option<&store::HeldStatus>,
    low: Option<LowSpace>,
    stopped: bool,
) -> serde_json::Map<String, Value> {
    let mut payload = serde_json::Map::new();
    payload.insert("sessionId".into(), json!(session));
    payload.insert("holding".into(), json!(status.is_some()));
    if let Some(status) = status {
        payload.insert("records".into(), json!(status.records));
        payload.insert("bytes".into(), json!(status.bytes));
        payload.insert("message".into(), json!(status.error));
        if stopped {
            payload.insert("stopped".into(), json!(true));
        }
    }
    if let Some(low) = low {
        payload.insert("lowSpace".into(), json!(true));
        payload.insert("freeBytes".into(), json!(low.free));
        payload.insert("journalBytes".into(), json!(low.journal));
    }
    payload
}
fn publish_journal_status(
    sessions: &LiveSessions,
    session: &str,
    status: Option<&store::HeldStatus>,
    low: Option<LowSpace>,
    stopped: bool,
) {
    let payload = journal_status_payload(session, status, low, stopped);
    sessions.broadcast_to_session(session, MessageType::NATIVE_JOURNAL_STATUS, payload, None);
}
impl JournalWatch {
    const LOOK: std::time::Duration = std::time::Duration::from_millis(250);
    /// A window opened meanwhile hears about it within this time.
    const REPEAT: std::time::Duration = std::time::Duration::from_secs(5);
    /// How often the free space of the chat's disk is looked at.
    const SPACE_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
    /// Holds the journal weakly: an aborted task goes away later than the turn, and the handle has to
    /// close with the turn so the next one takes over what it had in memory.
    fn start(
        sessions: Arc<LiveSessions>,
        session: String,
        journal: std::sync::Weak<Mutex<store::Journal>>,
    ) -> Self {
        let shown = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn({
            let (sessions, session, shown) = (sessions.clone(), session.clone(), shown.clone());
            async move {
                let mut said = None;
                let mut said_low = false;
                let mut low = None;
                let mut space_at: Option<std::time::Instant> = None;
                // The first look always says what is true: an earlier work of the chat that was
                // stopped may have left its held records on the line.
                let mut first = true;
                let mut since = std::time::Instant::now();
                loop {
                    tokio::time::sleep(Self::LOOK).await;
                    let Some(journal) = journal.upgrade() else {
                        break;
                    };
                    let due = space_at.is_none_or(|at| at.elapsed() >= Self::SPACE_EVERY);
                    let (status, dir) = {
                        let mut journal = lock(&journal);
                        journal.retry();
                        (journal.held_status(), due.then(|| journal.dir.clone()))
                    };
                    if let Some(dir) = dir {
                        space_at = Some(std::time::Instant::now());
                        low = look_at_space(&dir);
                    }
                    let error = status.as_ref().map(|status| status.error.clone());
                    if first
                        || error != said
                        || low.is_some() != said_low
                        || ((status.is_some() || low.is_some()) && since.elapsed() >= Self::REPEAT)
                    {
                        first = false;
                        publish_journal_status(&sessions, &session, status.as_ref(), low, false);
                        shown.store(status.is_some() || low.is_some(), Ordering::SeqCst);
                        said = error;
                        said_low = low.is_some();
                        since = std::time::Instant::now();
                    }
                }
            }
        });
        Self {
            task,
            shown,
            sessions,
            session,
        }
    }
    /// The work is over. What the disk still refuses (Stop's grace ran out) stays on the line with
    /// `stopped`, instead of the line going away as if everything were saved; the next watch of the
    /// chat says what is true then.
    fn finish(self, journal: &Mutex<store::Journal>) {
        self.task.abort();
        if let Some(status) = lock(journal).held_status() {
            self.shown.store(false, Ordering::SeqCst);
            publish_journal_status(&self.sessions, &self.session, Some(&status), None, true);
        }
    }
}
impl Drop for JournalWatch {
    fn drop(&mut self) {
        self.task.abort();
        if self.shown.load(Ordering::SeqCst) {
            publish_journal_status(&self.sessions, &self.session, None, None, false);
        }
    }
}

fn cancelled(run: &Run) -> Result<(), String> {
    if run.cancel.load(Ordering::SeqCst) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}
struct Pending {
    request: String,
    call: String,
    sender: oneshot::Sender<Decision>,
    /// The exact command this request may create a prefix rule for. `None` for every other tool and
    /// for MCP, whose approvals never carry a rule.
    command: Option<CommandApproval>,
    /// A `request_secret` card: the only request an answer may carry a value for.
    secret: bool,
    /// What this card may keep "in every chat": the exact identity it shows, for an MCP tool or
    /// resource, a web host or a web-search setup. `None` for every other card and for a
    /// delegated child, so an answer can never save anything the user was not shown.
    saved: Option<tool_approvals::SavedGrant>,
}
#[derive(Clone)]
struct CommandApproval {
    shell: String,
    roots: Vec<String>,
    environment_sha256: String,
    command: String,
}
#[derive(Clone, Default)]
pub(crate) struct Decision {
    pub approved: bool,
    pub session: bool,
    /// Allow network for this exact command. Only meaningful on Windows and only for a command.
    pub network: bool,
    /// What the user typed when they declined, for the model to read.
    pub reason: Option<String>,
    /// The fully bound rule `answer_inner` built after checking the user's prefix against the
    /// pending command. The turn persists it; nothing else ever creates one.
    pub rule: Option<policy::CommandRule>,
    pub rule_all_chats: bool,
    /// Keep this exact approval for every chat. Checked against the card's own `saved` identity
    /// by `answer_inner`.
    pub always: bool,
    /// The card's answers to an `ask_user` question, checked by `answer_question`.
    pub answers: Option<Value>,
    /// What the user typed on a `request_secret` card.
    pub secret: Option<secrets::SecretValue>,
}
/// What the prompt looked like for one request, so the UI's context row is emitted only when it
/// changes. Named fields, because the two rule and skill pairs are easy to swap as a tuple.
#[derive(PartialEq)]
struct PromptKey {
    rules: Vec<Value>,
    skipped: Vec<Value>,
    skills: Vec<Value>,
    skipped_skills: Vec<Value>,
    file_cap_reached: bool,
}
const MAX_DECLINE_REASON: usize = 4000;
/// How many replies in a row the provider's own filter may stop before the turn ends.
const MAX_FILTERED_RETRIES: u32 = 3;
/// What the model is told when its reply broke off several times in a row while it arrived. The partial
/// replies were never in the provider view, so this is all it knows of them. `call` is the tool it was
/// calling when the last one broke off.
fn cut_continue_prompt(call: Option<&str>) -> String {
    let during = match call {
        Some(call) => {
            format!(" It broke off while you were writing a call to `{call}`.")
        }
        None => String::new(),
    };
    format!("Notice from the AI Bridge harness, not written by the user: your last reply broke off several times and nothing of it was kept.{during} Continue in smaller steps: short replies, short tool arguments, large calls split into smaller ones.")
}
const FILTER_CONTINUE_PROMPT: &str = "The provider's content filter stopped your previous reply before it finished. Continue the task, wording your reply differently and leaving out the passage that may have triggered it.";
/// The user's answer to one pending permission request.
pub(crate) struct PermissionAnswer<'a> {
    pub run: &'a str,
    pub request: &'a str,
    pub call: &'a str,
    pub approved: bool,
    pub session: bool,
    /// Keep this approval for every chat ("Allow in every chat"); refused unless the card offered it.
    pub always: bool,
    /// Allow network for this exact command (Windows only; a rule never carries it).
    pub network: bool,
    /// `(prefix, all_chats)` for a command prefix rule the user typed.
    pub rule: Option<(String, bool)>,
    /// What the user typed when they declined.
    pub reason: Option<String>,
    /// The value typed on a `request_secret` card; refused on any other request.
    pub secret: Option<String>,
}
#[derive(Default)]
struct SessionGrants {
    roots: Vec<PathBuf>,
    edits: bool,
    mcp: HashSet<String>,
    commands: HashSet<String>,
    git: HashSet<String>,
    web: HashSet<String>,
    searches: HashSet<String>,
    /// Jira and Bitbucket change tools allowed for the rest of the chat, by tool name.
    atlassian: HashSet<String>,
    rules: Vec<policy::CommandRule>,
}
pub(crate) enum GrantKind<'a> {
    Edits,
    Mcp(&'a str),
    Command(&'a str),
    Git(&'a str),
    Web(&'a str),
    /// Web search for one named provider; switching provider is a new approval.
    WebSearch(&'a str),
    /// One Jira or Bitbucket change tool (a create or an update; a delete is never kept).
    Atlassian(&'a str),
}
impl SessionGrants {
    fn view(&self) -> Value {
        let mut hosts: Vec<&String> = self.web.iter().collect();
        hosts.sort();
        let mut prefixes: Vec<&str> = self.rules.iter().map(|rule| rule.prefix.as_str()).collect();
        prefixes.sort_unstable();
        prefixes.dedup();
        json!({
            "edits": self.edits,
            "commands": self.commands.len(),
            "git": self.git.len(),
            "webHosts": hosts,
            "webSearches": self.searches.len(),
            "mcp": self.mcp.len(),
            "atlassian": self.atlassian.len(),
            "rules": prefixes,
        })
    }
    fn allows(&self, kind: &GrantKind<'_>, roots: &[PathBuf]) -> bool {
        if self.roots != roots {
            return false;
        }
        match kind {
            GrantKind::Edits => self.edits,
            GrantKind::Mcp(key) => self.mcp.contains(*key),
            GrantKind::Command(key) => self.commands.contains(*key),
            GrantKind::Git(key) => self.git.contains(*key),
            GrantKind::Web(key) => self.web.contains(*key),
            GrantKind::WebSearch(key) => self.searches.contains(*key),
            GrantKind::Atlassian(key) => self.atlassian.contains(*key),
        }
    }
    fn allow(&mut self, kind: &GrantKind<'_>, roots: &[PathBuf]) {
        if self.roots != roots {
            *self = Self {
                roots: roots.to_vec(),
                ..Self::default()
            };
        }
        match kind {
            GrantKind::Edits => self.edits = true,
            GrantKind::Mcp(key) => {
                self.mcp.insert((*key).to_owned());
            }
            GrantKind::Command(key) => {
                self.commands.insert((*key).to_owned());
            }
            GrantKind::Git(key) => {
                self.git.insert((*key).to_owned());
            }
            GrantKind::Web(key) => {
                self.web.insert((*key).to_owned());
            }
            GrantKind::WebSearch(key) => {
                self.searches.insert((*key).to_owned());
            }
            GrantKind::Atlassian(key) => {
                self.atlassian.insert((*key).to_owned());
            }
        }
    }
    fn allow_rule(&mut self, rule: policy::CommandRule, roots: &[PathBuf]) {
        if self.roots != roots {
            *self = Self {
                roots: roots.to_vec(),
                ..Self::default()
            };
        }
        self.rules.push(rule);
    }
}
struct Lifecycle<'a> {
    runtime: &'a NativeRuntime,
    session: &'a str,
    run: Arc<Run>,
}
impl Drop for Lifecycle<'_> {
    fn drop(&mut self) {
        if !self.run.done.swap(true, Ordering::SeqCst) {
            self.run.cancel.store(true, Ordering::SeqCst);
            lock(&self.run.pending).take();
            self.runtime.clear_run(self.session, &self.run);
        }
    }
}
pub struct Run {
    id: String,
    /// The handle this run appends through; a second one would write conflicting sequence numbers.
    journal: Arc<Mutex<store::Journal>>,
    cancel: Arc<AtomicBool>,
    pending: Mutex<Option<Pending>>,
    mode: Arc<Mutex<String>>,
    read_only: bool,
    parent_mode: Option<Arc<Mutex<String>>>,
    task_id: String,
    group: Mutex<Option<Arc<delegation::Group>>>,
    child: Option<(Arc<delegation::Group>, Arc<delegation::Child>)>,
    requests: std::sync::atomic::AtomicU64,
    /// The turn stopped at a console run's `--max-turns`: it ends as `budget_exhausted`.
    budget_exhausted: AtomicBool,
    limiter: crate::tasks::TaskLimiter,
    done: AtomicBool,
    /// A waiting message was sent now ([`NativeRuntime::steer`]): this turn ends at its next boundary.
    steered: AtomicBool,
    /// One notice per run when the global rules file is unreadable; it is never fatal.
    rule_notice: AtomicBool,
    /// What the user typed on this run's `request_secret` cards. It ends with the run.
    secrets: secrets::Vault,
    /// Directories the model has read, listed, searched, edited or run a command in this turn.
    /// Nested project rules are loaded only for these directories.
    touched_dirs: Arc<Mutex<HashSet<PathBuf>>>,
    /// The files the chat has read or written, taken from its journal as each call is prepared;
    /// `write_file` replaces only those (`tools::read_first`).
    read_files: Arc<Mutex<tools::read_first::ReadFiles>>,
    /// The merge worktree `merge_task_results` opened in this turn, one of the lead's folders from
    /// then on. A later turn finds it in the chat's merge record.
    merge_root: Mutex<Option<PathBuf>>,
    /// The turn's opening workspace snapshot while it is taken beside the turn.
    opening: checkpoints::workspace::Opening,
}
impl Run {
    fn cancel_execution(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.limiter.mark_stopping(&self.task_id);
    }
    fn group(&self) -> Option<Arc<delegation::Group>> {
        lock(&self.group).clone()
    }
    /// The turn gives way to a steered message. Results of delegated tasks the model has not seen
    /// yet come first, because this run is the one that delivers them.
    fn gives_way(&self) -> bool {
        self.steered.load(Ordering::SeqCst)
            && self.group().is_none_or(|g| g.undelivered().is_empty())
    }
    /// Resolves when the model request in flight should be given up for a steered message.
    async fn given_way(&self) {
        while !self.gives_way() {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }
    fn plan_mode(&self) -> bool {
        self.read_only
            || *lock(&self.mode) == "plan"
            || self
                .parent_mode
                .as_ref()
                .is_some_and(|m| *lock(m) == "plan")
    }
    /// The user turned approvals off for this chat, a delegated child's parent included. The mode is
    /// only ever what the user picked in the composer: nothing in a project sets it.
    fn bypass(&self) -> bool {
        !self.plan_mode()
            && (*lock(&self.mode) == "bypass"
                || self
                    .parent_mode
                    .as_ref()
                    .is_some_and(|m| *lock(m) == "bypass"))
    }
}
#[async_trait::async_trait]
impl LiveProcess for Run {
    fn pid(&self) -> Option<u32> {
        None
    }
    fn is_writable(&self) -> bool {
        false
    }
    async fn terminate(&self) {
        self.interrupt();
        while !self.done.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
    fn is_workflow_running(&self, _: &str) -> bool {
        false
    }
    fn interrupt(&self) -> bool {
        self.cancel_execution();
        if let Some(group) = lock(&self.group).clone() {
            group.cancel_all();
        }
        true
    }
    fn runs_unwatched(&self) -> bool {
        !self.done.load(Ordering::SeqCst)
    }
}
#[cfg(test)]
type CleanupBarrier = (oneshot::Sender<()>, oneshot::Receiver<()>);
#[cfg(test)]
type ChildCaptureHook = Box<dyn FnOnce(&worktrees::WorktreeIntent) + Send>;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_IMAGES: usize = 4;
const MAX_TEXT_FILES: usize = 10;
const MAX_TEXT_FILE_BYTES: usize = 256 * 1024;
const MAX_TEXT_TOTAL_BYTES: usize = 1024 * 1024;
/// The image formats this app stores and sends, in one place for the admission gate and the store.
const IMAGE_MIME_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

fn image_mime(attachment: &Value) -> Option<&str> {
    attachment["mimeType"]
        .as_str()
        .filter(|mime| IMAGE_MIME_TYPES.contains(mime))
}

/// Read and check one attached text file. The rules live here so the admission gate and the store
/// cannot disagree: `decode` refuses NULs and control bytes, so a binary file is named, never
/// attached.
fn read_text_file(source: &str) -> Result<(Vec<u8>, files::Encoding), String> {
    Ok(read_text_file_until(source, None)?.expect("a read without a deadline always ends"))
}

/// [`read_text_file`] that stops reading a PDF or an office document at `deadline`: `None` then, the
/// file not judged. The extraction goes on in its thread and keeps its text, so the read that the
/// store makes when the turn starts is usually free.
fn read_text_file_until(
    source: &str,
    deadline: Option<std::time::Instant>,
) -> Result<Option<(Vec<u8>, files::Encoding)>, String> {
    let path = std::path::Path::new(source);
    let document = tools::pdf::is_pdf(path)
        .then_some(false)
        .or_else(|| tools::office::kind_of(path).map(|_| true));
    if let Some(office) = document {
        let remaining = match deadline {
            Some(deadline) => {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Ok(None);
                }
                left
            }
            None => std::time::Duration::MAX,
        };
        let read = if office {
            read_office_text(source, remaining)
        } else {
            read_pdf_text(source, remaining)
        };
        return match read {
            // Out of time is not a verdict on the file.
            Err(_) if deadline.is_some_and(|d| std::time::Instant::now() >= d) => Ok(None),
            read => read.map(Some),
        };
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .open(source)
        .map_err(|_| format!("Could not read the attached file: {source}"))?;
    let mut bytes = Vec::new();
    use std::io::Read as _;
    (&mut file)
        .take((MAX_TEXT_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("Could not read the attached file: {source}"))?;
    if bytes.is_empty() {
        return Err("An empty file has nothing to attach.".into());
    }
    if bytes.len() > MAX_TEXT_FILE_BYTES {
        return Err(format!(
            "A text attachment must be at most {} KiB.",
            MAX_TEXT_FILE_BYTES / 1024
        ));
    }
    let (_, encoding) = files::decode(&bytes)
        .map_err(|_| format!("{source} is not a text file; binary files are refused."))?;
    Ok(Some((bytes, encoding)))
}

/// A PDF attached to a message carries its text, as a text file does: the model reads text on any
/// provider. The stored copy, its hash and its size are of that text.
fn read_pdf_text(
    source: &str,
    max_time: std::time::Duration,
) -> Result<(Vec<u8>, files::Encoding), String> {
    let pdf = tools::pdf::read_for(std::path::Path::new(source), || false, max_time)
        .map_err(|error| format!("{source}: {error}"))?;
    if pdf.empty.len() + pdf.failed.len() == pdf.pages {
        return Err(format!(
            "{source} has no text to attach: its pages are probably scanned images."
        ));
    }
    if pdf.text.len() > MAX_TEXT_FILE_BYTES {
        return Err(format!(
            "The text of {source} is {} KiB, more than the {} KiB an attachment carries. Put it in the project folder and ask the agent to read it with read_file, or attach a shorter part.",
            pdf.text.len().div_ceil(1024),
            MAX_TEXT_FILE_BYTES / 1024
        ));
    }
    Ok((pdf.text.as_bytes().to_vec(), files::Encoding::Utf8))
}

/// A DOCX, XLSX, ODT or ODS attached to a message carries its text, as a PDF does. The stored copy,
/// its hash and its size are of that text.
fn read_office_text(
    source: &str,
    max_time: std::time::Duration,
) -> Result<(Vec<u8>, files::Encoding), String> {
    let document = tools::office::read_for(std::path::Path::new(source), || false, max_time)
        .map_err(|error| format!("{source}: {error}"))?;
    if document.truncated || document.text.len() > MAX_TEXT_FILE_BYTES {
        return Err(format!(
            "The text of {source} is more than the {} KiB an attachment carries. Put it in the project folder and ask the agent to read it with read_file, or attach a shorter part.",
            MAX_TEXT_FILE_BYTES / 1024
        ));
    }
    Ok((document.text.as_bytes().to_vec(), files::Encoding::Utf8))
}

/// How old a temporary folder or file must be before it is taken for one a crash left. Each lasts one
/// operation of seconds, so one this old belongs to nothing that still runs.
pub(crate) const LEFTOVER_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Remove what a crash left in `parent`: the entries whose name `matches`, unchanged for `age`. Each
/// is removed when its operation ends, so only a process that died leaves one; without this they
/// would pile up for as long as the app is used. A link is removed, never followed.
pub(crate) fn remove_leftovers(
    parent: &std::path::Path,
    age: std::time::Duration,
    matches: impl Fn(&str) -> bool,
) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(&matches) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|elapsed| elapsed >= age);
        if !old {
            continue;
        }
        let path = entry.path();
        let _ = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}

/// Everything an attachment must satisfy, in one place: `admit_native` runs this before it
/// acknowledges a send, and [`save_attachments`] runs it again before writing, so a refusal is an
/// error on that send instead of a turn that starts and fails afterwards. Image *bytes* are the
/// store's business (it decodes them anyway); this checks the declared type and that data is there.
pub(crate) fn validate_attachments(attachments: &[Value]) -> Result<(), String> {
    validate_attachments_until(attachments, None)
}

/// How long a send may spend reading its PDFs and office documents before it is acknowledged. The
/// client answers a request after 30 seconds, so the acknowledgement must come well inside that.
pub(crate) const ADMISSION_BUDGET: std::time::Duration = std::time::Duration::from_secs(20);

/// [`validate_attachments`] that spends at most `budget` on documents, on a blocking thread: the
/// reading of a document is minutes of work for the worst file and must not hold a runtime thread.
/// A document not judged in time is accepted here and judged by the store when the turn starts,
/// where a refusal is reported on the turn (the text is usually cached by then).
pub(crate) async fn validate_attachments_within(
    attachments: &[Value],
    budget: std::time::Duration,
) -> Result<(), String> {
    if !attachments.iter().any(|a| a["type"] == "file") {
        return validate_attachments(attachments);
    }
    let attachments = attachments.to_vec();
    tokio::task::spawn_blocking(move || {
        validate_attachments_until(&attachments, Some(std::time::Instant::now() + budget))
    })
    .await
    .map_err(|_| "Checking the attachments was interrupted.".to_string())?
}

fn validate_attachments_until(
    attachments: &[Value],
    deadline: Option<std::time::Instant>,
) -> Result<(), String> {
    if attachments.is_empty() {
        return Ok(());
    }
    if attachments.iter().filter(|a| a["type"] == "image").count() > MAX_IMAGES {
        return Err(format!(
            "At most {MAX_IMAGES} image attachments are allowed."
        ));
    }
    if attachments.iter().filter(|a| a["type"] == "file").count() > MAX_TEXT_FILES {
        return Err(format!(
            "At most {MAX_TEXT_FILES} text-file attachments are allowed."
        ));
    }
    if attachments.iter().filter(|a| a["type"] == "team").count() > 1 {
        return Err("A message carries at most one team template.".into());
    }
    let mut text_bytes = 0usize;
    for attachment in attachments {
        match attachment["type"].as_str() {
            Some("image") => {
                image_mime(attachment).ok_or("Unsupported image attachment type.")?;
                attachment["base64"]
                    .as_str()
                    .filter(|base64| !base64.is_empty())
                    .ok_or("The image attachment has no data.")?;
            }
            Some("file") => {
                let source = attachment["absolutePath"]
                    .as_str()
                    .filter(|path| !path.is_empty())
                    .ok_or("The file attachment has no path.")?;
                let Some((bytes, _)) = read_text_file_until(source, deadline)? else {
                    continue;
                };
                text_bytes = text_bytes.saturating_add(bytes.len());
                if text_bytes > MAX_TEXT_TOTAL_BYTES {
                    return Err(format!(
                        "The text attachments exceed the {} KiB per-message limit.",
                        MAX_TEXT_TOTAL_BYTES / 1024
                    ));
                }
            }
            Some("folder") => {
                return Err("Folders are not attached. Attach individual text files.".into())
            }
            // Only its id counts on a send; the template itself is read from the user's file.
            Some("team") => {
                attachment["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .ok_or("The team attachment names no template.")?;
            }
            _ => return Err("Unsupported attachment type.".into()),
        }
    }
    Ok(())
}

/// Store image and text-file attachments. The journal keeps only the relative stored path, MIME
/// type or text encoding, SHA-256 and byte count; the exact bytes live in the session folder.
fn save_attachments(dir: &std::path::Path, attachments: &[Value]) -> Result<Vec<Value>, String> {
    validate_attachments(attachments)?;
    if attachments.is_empty() {
        return Ok(vec![]);
    }
    let image_dir = dir.join("images");
    let file_dir = dir.join("files");
    let mut saved = Vec::with_capacity(attachments.len());
    let mut image_bytes = 0usize;
    for attachment in attachments {
        match attachment["type"].as_str() {
            Some("image") => {
                std::fs::create_dir_all(&image_dir)
                    .map_err(|_| "Image attachment storage is unavailable.")?;
                let mime = image_mime(attachment).ok_or("Unsupported image attachment type.")?;
                let base64 = attachment["base64"]
                    .as_str()
                    .ok_or("The image attachment has no data.")?;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(base64)
                    .map_err(|_| "The image attachment is not valid base64.")?;
                if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
                    return Err("An image attachment must contain 1–10 MiB.".into());
                }
                let magic = match mime {
                    "image/png" => {
                        bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
                    }
                    "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
                    "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
                    _ => {
                        bytes.starts_with(b"RIFF") && bytes.len() >= 12 && &bytes[8..12] == b"WEBP"
                    }
                };
                if !magic {
                    return Err("The image attachment content does not match its MIME type.".into());
                }
                image_bytes = image_bytes.saturating_add(bytes.len());
                if image_bytes > 20 * 1024 * 1024 {
                    return Err("The image attachments exceed the 20 MiB per-turn limit.".into());
                }
                let hash = mcp::digest(&bytes);
                let extension = match mime {
                    "image/png" => "png",
                    "image/jpeg" => "jpg",
                    "image/gif" => "gif",
                    _ => "webp",
                };
                let file_name = format!("{hash}.{extension}");
                store_attachment(&image_dir, &file_name, &bytes)?;
                saved.push(json!({
                    "type":"image",
                    "fileName":attachment["fileName"].as_str().unwrap_or("image"),
                    "mimeType":mime,
                    "path":format!("images/{file_name}"),
                    "sha256":hash,
                    "bytes":bytes.len(),
                }));
            }
            Some("file") => {
                let source = attachment["absolutePath"]
                    .as_str()
                    .filter(|path| !path.is_empty())
                    .ok_or("The file attachment has no path.")?;
                // Read again here: the file may have changed since admission, and the store is the
                // authority on what is written and journaled.
                let (bytes, encoding) = read_text_file(source)?;
                std::fs::create_dir_all(&file_dir)
                    .map_err(|_| "Text attachment storage is unavailable.")?;
                let hash = files::hash(&bytes);
                let file_name = format!("{hash}.txt");
                store_attachment(&file_dir, &file_name, &bytes)?;
                // A message sent again reads the chat's stored copy, and says where the file
                // first came from, so the model sees the same path as in the first turn.
                // Only for that: a path a client names for a file it attaches now is the file's
                // own, never one it claims the file came from.
                let resent = std::path::Path::new(source).starts_with(&file_dir);
                let shown = attachment["sourcePath"]
                    .as_str()
                    .filter(|path| resent && !path.is_empty())
                    .unwrap_or(source);
                saved.push(json!({
                    "type":"file",
                    "fileName":attachment["fileName"].as_str().unwrap_or("file.txt"),
                    "sourcePath":shown,
                    "encoding":encoding_name(encoding),
                    "path":format!("files/{file_name}"),
                    "sha256":hash,
                    "bytes":bytes.len(),
                }));
            }
            // The snapshot `resolve_team_attachments` made: the journal keeps the team as it was.
            Some("team") => saved.push(attachment.clone()),
            // `validate_attachments` refused every other type for this same call.
            _ => return Err("Unsupported attachment type.".into()),
        }
    }
    Ok(saved)
}

fn encoding_name(encoding: files::Encoding) -> &'static str {
    match encoding {
        files::Encoding::Utf8 => "utf-8",
        files::Encoding::Utf8Bom => "utf-8-bom",
        files::Encoding::Utf16Le => "utf-16le",
        files::Encoding::Utf16Be => "utf-16be",
    }
}

/// Write one content-addressed attachment; an identical existing copy is reused.
fn store_attachment(dir: &std::path::Path, file_name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = dir.join(file_name);
    let valid_existing = std::fs::symlink_metadata(&path)
        .ok()
        .filter(|metadata| metadata.file_type().is_file())
        .and_then(|_| std::fs::read(&path).ok())
        .is_some_and(|existing| existing == bytes);
    if valid_existing {
        return Ok(());
    }
    if path.exists() {
        std::fs::remove_file(&path).map_err(|_| "An attachment could not be replaced.")?;
    }
    let temporary = dir.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temporary)
        .map_err(|_| "An attachment could not be stored.")?;
    std::io::Write::write_all(&mut file, bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "An attachment could not be stored.")?;
    if std::fs::rename(&temporary, &path).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return Err("An attachment could not be stored.".into());
    }
    Ok(())
}

/// Whether an approval names Git metadata: the one path of a file tool, or any file of a patch
/// (`apply_patch` has no `path` of its own, and its card used to skip on a chat's edit grant).
fn touches_git_metadata(preview: &Value) -> bool {
    preview["path"]
        .as_str()
        .into_iter()
        .chain(tools::patch::targets(preview))
        .any(|path| {
            path.split(['/', '\\'])
                .any(|part| part.eq_ignore_ascii_case(".git"))
        })
}

fn has_multiple_links(path: &str) -> bool {
    #[cfg(unix)]
    {
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            return false;
        };
        use std::os::unix::fs::MetadataExt;
        metadata.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::{
            Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{
                CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
                FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
                FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            },
        };
        let wide: Vec<u16> = std::path::Path::new(path)
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: wide is NUL terminated, the handle is checked and closed after the query.
        unsafe {
            // The open does not follow a link, so the record is the file's own.
            let handle = CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            let ok = GetFileInformationByHandle(handle, &mut info);
            CloseHandle(handle);
            ok != 0 && info.nNumberOfLinks > 1
        }
    }
}

fn plan_steps(args: &Value) -> Result<Value, String> {
    let steps = args
        .get("steps")
        .and_then(Value::as_array)
        .ok_or("steps must be an array")?;
    if steps.is_empty() || steps.len() > 20 {
        return Err("steps must contain between 1 and 20 items".into());
    }
    let mut in_progress = 0;
    let mut clean = Vec::with_capacity(steps.len());
    for step in steps {
        let text = step["step"]
            .as_str()
            .filter(|text| !text.trim().is_empty() && text.chars().count() <= 500)
            .ok_or("each step must contain 1–500 characters")?;
        let status = step["status"]
            .as_str()
            .filter(|status| matches!(*status, "pending" | "in_progress" | "done"))
            .ok_or("each step status must be pending, in_progress or done")?;
        if status == "in_progress" {
            in_progress += 1;
        }
        clean.push(json!({"step":text,"status":status}));
    }
    if in_progress > 1 {
        return Err("at most one step may be in_progress".into());
    }
    Ok(json!(clean))
}

pub struct NativeRuntime {
    pub config: config::ProviderConfig,
    pub commands: commands::Commands,
    pub skills: skills::Skills,
    pub agents: agents::Agents,
    pub hooks: hooks::Hooks,
    pub plugins: plugins::Plugins,
    pub system_prompt: system_prompt::SystemPrompt,
    pub web_search: web_search::WebSearch,
    /// The indexes `search_code` reads, one a project, shared by every chat of the process.
    pub code_index: Arc<tools::code_search::CodeIndex>,
    pub formatter: formatter::Formatter,
    pub teams: teams::Teams,
    pub memory: memory::Memory,
    pub mcp: mcp::NativeMcp,
    pub store: store::Store,
    sessions: Arc<LiveSessions>,
    tasks: Arc<RuntimeTasks>,
    runs: Mutex<HashMap<String, Arc<Run>>>,
    /// The question texts each open `ask_user` request expects answers to.
    questions: Mutex<HashMap<String, Vec<String>>>,
    /// What each open `offer_new_chat` request hands the window when the user moves the message.
    offers: Mutex<HashMap<String, Value>>,
    /// What the plan the user approves on each open `propose_task_plan` card is checked against.
    task_plans: Mutex<HashMap<String, task_plan::Rules>>,
    pub checkpoints: checkpoints::Checkpoints,
    pub compaction: compaction::Compactions,
    groups: Mutex<HashMap<(PathBuf, String), Arc<delegation::Group>>>,
    effects: Arc<workspace::Effects>,
    pub worktrees: worktrees::Worktrees,
    /// The supervised background processes the agent started, per chat.
    pub processes: Arc<processes::Processes>,
    pub(crate) admission: Mutex<()>,
    /// The chats whose goal is waiting out a provider outage.
    goal_outages: goal::Outages,
    monitor: monitor::Monitor,
    /// The app is closing: what stops now was not stopped by the user, so a goal stays as it was.
    stopping: AtomicBool,
    /// Nobody can answer a card in this process: what to tell the model when one is declined.
    unattended: std::sync::OnceLock<String>,
    /// What a console run's command line asks of this process's turns (`--allowed-tools` and the rest).
    headless: std::sync::OnceLock<headless::HeadlessPolicy>,
    /// Whether the machine is kept awake: the queue's own, which counts this runtime's turns too.
    awake: Arc<crate::tasks::keep_awake::KeepAwake>,
    /// The keeper of the chats' queue files, which keeps a message's copy while its turn's
    /// `turn_started` record waits for the disk. None in a runtime built without the app's services.
    queue_keeper: std::sync::OnceLock<std::sync::Weak<queue_file::QueueKeeper>>,
    /// The user's Jira and Bitbucket connections and what waits for them, for the board's tools
    /// (`atlassian::agent_tools`). Unset where no host provides them (a unit test).
    atlassian: std::sync::OnceLock<(
        Arc<crate::atlassian::Atlassian>,
        Arc<crate::atlassian::work::Work>,
    )>,
    grants: Mutex<HashMap<String, SessionGrants>>,
    rules: permission_rules::RuleStore,
    pub(crate) task_applies: apply::Applies,
    pub(crate) task_reverts: crate::native::revert::Reverts,
    budgets: Mutex<HashMap<String, (String, crate::chat::context_budget::ContextBudget)>>,
    /// The timers that summarize a chat left alone (`idle_compaction`).
    idle: idle_compaction::IdleTimers,
    /// The chats whose `SessionStart` hooks already ran in this app run.
    hook_sessions: Mutex<HashSet<String>>,
    /// The hooks no turn waits for (`"async": true`), per chat.
    background_hooks: hooks::background::Background,
    data_dir: PathBuf,
    toolchain_home: Option<PathBuf>,
    chat_dir: PathBuf,
    /// Claude's folder when the app's settings name none, read only for the response language.
    claude_config_dir: PathBuf,
    #[cfg(test)]
    panic_after_delegation: AtomicBool,
    #[cfg(test)]
    before_child_enqueue: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    before_reconcile_lock: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    before_native_cleanup: Mutex<HashMap<String, CleanupBarrier>>,
    #[cfg(test)]
    before_child_capture: Mutex<Option<ChildCaptureHook>>,
    /// Whether a child's report that lacks sections is sent back. Off in tests, whose gateways
    /// script every reply; the tests of the reminder turn it on.
    #[cfg(test)]
    report_reminders: AtomicBool,
    /// Whether a turn that changed files and ran nothing after is asked to check them
    /// (`early_stop::unverified_writes`). Off in tests for the same reason; its tests turn it on.
    #[cfg(test)]
    verify_nudges: AtomicBool,
    /// Holds a turn after its queue slot started it and before its run is registered.
    #[cfg(test)]
    before_run_registered: Mutex<HashMap<String, CleanupBarrier>>,
}
pub struct Turn {
    pub session_id: String,
    pub working_dir: String,
    pub content: String,
    pub attachments: Vec<Value>,
    pub message_id: String,
    pub mode: Option<String>,
    pub roots: Vec<PathBuf>,
    pub operation: Option<checkpoints::OperationGuard>,
    /// The condition this send sets as the chat's goal (`/goal <condition>`).
    pub goal: Option<String>,
    /// Who started this turn, when it was not the user: journaled so the UI can say so.
    pub origin: Option<&'static str>,
}
impl NativeRuntime {
    /// The machine this app runs on, for what only the host can ask of it.
    pub fn set_host(&self, host: Arc<dyn crate::host::Host>) {
        self.awake.set_host(host);
    }
    /// The keeper of the chats' queue files, told when a turn's message waits in memory for the disk.
    /// The connections the Jira and Bitbucket tools use. Set once, when the services are built.
    pub fn set_atlassian(
        &self,
        atlassian: Arc<crate::atlassian::Atlassian>,
        work: Arc<crate::atlassian::work::Work>,
    ) {
        let _ = self.atlassian.set((atlassian, work));
    }

    pub fn set_queue_keeper(&self, keeper: &Arc<queue_file::QueueKeeper>) {
        let _ = self.queue_keeper.set(Arc::downgrade(keeper));
    }
    /// This process has no window, so every card is declined the moment it is raised and the model
    /// reads `reason`. It says which turns ran that way (`origin: headless`) and what was declined.
    pub fn set_unattended(&self, reason: &str) {
        let _ = self.unattended.set(reason.to_owned());
    }
    /// What a console run's command line asks of every turn of this process, children included. The
    /// first one set stays: a process runs one command line.
    pub fn set_headless_policy(&self, policy: headless::HeadlessPolicy) {
        if !policy.is_empty() {
            let _ = self.headless.set(policy);
        }
    }
    fn headless_policy(&self) -> Option<&headless::HeadlessPolicy> {
        self.headless.get()
    }
    /// From here on a script answers every request of this runtime. Only a console run and the tests
    /// get here. Such a run is about the chat going on, so it takes no workspace snapshots and pays for
    /// no power cut, which is what lets it go through days of faults in seconds.
    pub fn simulate(&self, simulation: Arc<simulate::Simulation>) {
        self.config.set_simulation(simulation);
        self.store.relax_sync();
    }
    pub fn new(paths: &Paths, sessions: Arc<LiveSessions>, tasks: Arc<RuntimeTasks>) -> Arc<Self> {
        let awake = Arc::clone(tasks.keep_awake());
        Arc::new(Self {
            config: config::ProviderConfig::new(paths),
            commands: commands::Commands::new(paths),
            skills: skills::Skills::new(paths),
            agents: agents::Agents::new(paths),
            hooks: hooks::Hooks::new(paths),
            plugins: plugins::Plugins::at(&paths.data_dir()),
            system_prompt: system_prompt::SystemPrompt::new(paths),
            web_search: web_search::WebSearch::new(paths),
            code_index: Arc::new(tools::code_search::CodeIndex::new(&paths.data_dir())),
            formatter: formatter::Formatter::new(paths),
            teams: teams::Teams::new(paths),
            memory: memory::Memory::new(paths),
            mcp: mcp::NativeMcp::new(paths),
            store: store::Store::new(paths),
            sessions,
            tasks,
            runs: Mutex::new(HashMap::new()),
            questions: Mutex::default(),
            offers: Mutex::default(),
            task_plans: Mutex::default(),
            checkpoints: checkpoints::Checkpoints::new(paths),
            compaction: compaction::Compactions::default(),
            groups: Mutex::default(),
            effects: Arc::default(),
            worktrees: worktrees::Worktrees::new(paths),
            processes: Arc::new(processes::Processes::new()),
            admission: Mutex::default(),
            goal_outages: Mutex::default(),
            monitor: monitor::Monitor::default(),
            stopping: AtomicBool::new(false),
            unattended: std::sync::OnceLock::new(),
            headless: std::sync::OnceLock::new(),
            awake,
            grants: Mutex::default(),
            rules: permission_rules::RuleStore::new(paths),
            task_applies: Default::default(),
            task_reverts: Default::default(),
            budgets: Mutex::default(),
            idle: Default::default(),
            hook_sessions: Mutex::default(),
            background_hooks: hooks::background::Background::default(),
            data_dir: paths.data_dir().to_path_buf(),
            toolchain_home: Some(paths.home().to_path_buf()),
            chat_dir: paths.chat_dir(),
            claude_config_dir: paths.default_claude_config_dir(),
            queue_keeper: std::sync::OnceLock::new(),
            atlassian: std::sync::OnceLock::new(),
            #[cfg(test)]
            panic_after_delegation: AtomicBool::new(false),
            #[cfg(test)]
            before_child_enqueue: Mutex::new(None),
            #[cfg(test)]
            before_reconcile_lock: Mutex::new(None),
            #[cfg(test)]
            before_native_cleanup: Mutex::new(HashMap::new()),
            #[cfg(test)]
            before_child_capture: Mutex::new(None),
            #[cfg(test)]
            report_reminders: AtomicBool::new(false),
            #[cfg(test)]
            verify_nudges: AtomicBool::new(false),
            #[cfg(test)]
            before_run_registered: Mutex::new(HashMap::new()),
        })
    }
    #[cfg(not(test))]
    fn reminds_reports(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn reminds_reports(&self) -> bool {
        self.report_reminders.load(Ordering::SeqCst)
    }
    #[cfg(not(test))]
    fn nudges_verification(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn nudges_verification(&self) -> bool {
        self.verify_nudges.load(Ordering::SeqCst)
    }
    pub fn active(&self, id: &str) -> bool {
        lock(&self.runs).contains_key(id)
    }
    /// Ask the servers of the app's own plugins what they offer, before a message needs it: when the
    /// app starts, when the user begins to type, and again after a while beside a turn. Never waits.
    pub fn warm_app_servers(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        tokio::spawn(async move { runtime.mcp.warm().await });
    }
    /// Bring the `search_code` index of a chat's folder up to date before the chat's next message,
    /// as a turn's start does, when the active provider profile names an embedding model. Never
    /// waits and never fails; the folder of the chats without a project has no index.
    pub fn warm_code_index(&self, working_dir: &str) {
        let dir = PathBuf::from(working_dir);
        let folderless = crate::projects::working_dir::is_same_working_dir(
            working_dir,
            &self.chat_dir.to_string_lossy(),
        );
        if folderless || !dir.is_dir() {
            return;
        }
        let Ok(profile) = self.config.load() else {
            return;
        };
        let Some(embedder) = tools::code_search::Embedder::for_profile(&profile) else {
            return;
        };
        let search = tools::code_search::Search {
            index: Arc::clone(&self.code_index),
            embedder: Arc::new(embedder),
            source: None,
        };
        self.code_index.warm(&search, &[dir]);
    }
    /// The profile a chat's next request uses: its own saved model choice, else the active profile.
    pub(crate) fn profile_for(&self, cwd: &str, session: &str) -> Result<config::Profile, String> {
        let choice = self.store.model_choice(cwd, session)?;
        self.config.resolve(choice.as_ref())
    }
    /// The model the picker and the composer show for one chat (or for a chat that has not started).
    /// It reads the public profile only, so a missing credential never hides the chat's model.
    pub fn chat_model(&self, cwd: Option<&str>, session: Option<&str>) -> Result<Value, String> {
        let choice = match (cwd, session) {
            (Some(cwd), Some(session)) => self.store.model_choice(cwd, session)?,
            _ => None,
        };
        let provider = self.config.get()?;
        let profiles = provider["profiles"].as_array().cloned().unwrap_or_default();
        let active = profiles
            .iter()
            .find(|profile| profile["id"] == provider["activeProfileId"])
            .cloned()
            .unwrap_or(Value::Null);
        let view = |profile: &Value, model: Value, missing: bool| json!({"profileId":profile["id"],"profileName":profile["name"],"protocol":profile["protocol"],"model":model,"imageInput":profile["imageInput"]==true,"contextWindow":profile["contextWindow"],"choiceMissing":missing});
        let Some(choice) = choice else {
            return Ok(view(&active, active["model"].clone(), false));
        };
        match profiles
            .iter()
            .find(|profile| profile["id"] == choice["profileId"])
        {
            Some(profile) => Ok(view(profile, choice["model"].clone(), false)),
            // The chat keeps failing closed; the picker only says why.
            None => Ok(view(&active, active["model"].clone(), true)),
        }
    }
    /// `GET_NATIVE_IMAGE`: the stored copy of one journaled image, for the transcript to draw.
    pub fn stored_image(
        &self,
        cwd: &str,
        session: &str,
        attachment: &Value,
    ) -> Result<Value, String> {
        let dir = self.store.directory(cwd, session)?;
        let bytes = compaction::context::image_bytes(&dir, attachment)
            .ok_or("This image is no longer available.")?;
        let extension = attachment["path"]
            .as_str()
            .and_then(|path| path.rsplit_once('.'))
            .map(|(_, extension)| extension);
        let mime = match extension {
            Some("jpg") => "image/jpeg",
            Some("gif") => "image/gif",
            Some("webp") => "image/webp",
            _ => "image/png",
        };
        let base64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        Ok(json!({"mimeType":mime,"base64":base64}))
    }
    /// `SET_NATIVE_MODEL`: applies from the next request and is journaled as an app-owned event.
    /// Nothing changes while a turn is running or queued for this chat.
    pub fn set_model(
        &self,
        cwd: &str,
        session: &str,
        profile_id: &str,
        model: &str,
    ) -> Result<Value, String> {
        let _gate = lock(&self.admission);
        if self.active(session) || self.tasks.limiter().has_task(session) {
            return Err("Wait for the running turn to finish before changing the model.".into());
        }
        self.store.ensure_root(cwd, session)?;
        let choice = json!({"profileId":profile_id,"model":model});
        // Resolve first: an unknown profile or an unusable model changes nothing.
        let profile = self.config.resolve(Some(&choice))?;
        let previous = self.store.model_choice(cwd, session)?;
        self.store.set_model_choice(cwd, session, &choice)?;
        let event = json!({"type":"model_switched","profileId":profile.id,"profileName":profile.public["name"],"protocol":profile.public["protocol"],"model":profile.public["model"]});
        // A chat that has not sent anything has no transcript to record the switch in.
        if self.store.exists(cwd, session) {
            let journalled = self
                .store
                .open(cwd, session)
                .and_then(|journal| self.emit(&Mutex::new(journal), "app", event.clone(), None));
            if let Err(error) = journalled {
                // A switch the transcript cannot record is not applied either.
                let _ = self
                    .store
                    .set_model_choice(cwd, session, &previous.unwrap_or(Value::Null));
                return Err(error);
            }
        }
        Ok(event)
    }
    /// Read-only inventory of retained task packages; no chat, journal or source is inspected.
    pub fn retention(&self) -> Result<Value, String> {
        self.worktrees.retention()
    }
    /// The global command prefix rules as the settings list shows them. `Err` is a notice, never a
    /// reason to widen anything.
    pub(crate) fn permission_rules(&self) -> Result<Vec<Value>, String> {
        self.rules
            .list()
            .map(|rules| permission_rules::public_rules(&rules))
    }
    /// The global deny rules as the settings list shows them. `Err` is the same notice as above.
    pub(crate) fn permission_deny_rules(&self) -> Result<Vec<policy::DenyRule>, String> {
        self.rules.list_deny()
    }
    /// Add one global deny rule on the user's explicit action in Settings.
    pub(crate) async fn create_permission_deny_rule(
        &self,
        prefix: &str,
    ) -> Result<policy::DenyRule, String> {
        self.rules.add_deny(prefix).await
    }
    /// Delete exactly one global rule. A file that cannot be read is refused, never rewritten.
    pub(crate) async fn delete_permission_rule(&self, id: &str) -> Result<(), String> {
        self.rules.delete(id).await
    }
    /// The tool approval modes (a group not listed is the default card) and the grants saved for
    /// every chat, as Settings shows them. A file that cannot be read is empty plus a `notice`.
    pub(crate) fn tool_approvals(&self) -> Value {
        match (self.rules.tool_modes(), self.rules.list_grants()) {
            (Ok(modes), Ok(grants)) => json!({"modes": modes, "grants": grants}),
            (Err(notice), _) | (_, Err(notice)) => {
                json!({"modes": {}, "grants": [], "notice": notice})
            }
        }
    }
    /// Set one group's mode on the user's explicit action; `default` removes it.
    pub(crate) async fn set_tool_approval_mode(
        &self,
        group: &str,
        mode: &str,
    ) -> Result<(), String> {
        let group = tool_approvals::ToolGroup::parse(group).ok_or("Unknown tool group.")?;
        let mode = match mode {
            "default" => None,
            other => Some(tool_approvals::ApprovalMode::parse(other).ok_or("Unknown mode.")?),
        };
        self.rules.set_tool_mode(group, mode).await
    }
    /// Delete exactly one grant saved for every chat. A file that cannot be read is refused.
    pub(crate) async fn delete_tool_grant(&self, id: &str) -> Result<(), String> {
        self.rules.delete_grant(id).await
    }
    /// Delete one retained package after the explicit user action; an active child is refused.
    pub fn delete_retained(&self, id: &str) -> Result<(), String> {
        if let Some(child) = self.worktrees.owner_child_session(id) {
            if self.active(&child) || self.tasks.limiter().has_task(&child) {
                return Err(
                    "This retained task is still queued or running. Wait or cancel it first."
                        .into(),
                );
            }
        }
        self.worktrees.delete_package(id)
    }
    /// "Send now" on this chat's waiting message: the limiter moved it to the front of the queue, and
    /// the running turn ends at its next boundary so that it starts at once, as a turn of its own.
    /// Every turn stays one run in the journal, so history, checkpoints, compaction and fork need no
    /// mid-turn message. A tool batch in flight, its approvals included, finishes first. With no run
    /// the turn already ended and the queue starts the message anyway.
    pub fn steer(&self, id: &str) {
        if let Some(run) = lock(&self.runs).get(id) {
            run.steered.store(true, Ordering::SeqCst);
        }
    }
    /// Interrupt only the running turn of this chat, as Stop does to that turn, leaving its background
    /// processes and a summary that is being made alone. Returns whether a turn was running.
    pub fn interrupt_turn(&self, id: &str) -> bool {
        lock(&self.runs).get(id).is_some_and(|run| {
            run.interrupt();
            true
        })
    }
    pub fn stop(&self, id: &str) -> bool {
        // A chat stop ends the background processes it started, whether or not a
        // turn is running; they belong to the conversation, not to the turn.
        let stopped_processes = !self.processes.stop_session(id).is_empty();
        if stopped_processes {
            self.push_processes(id);
        }
        if self.compaction.stop(self, id) {
            return true;
        }
        if let Some(r) = lock(&self.runs).get(id) {
            r.interrupt();
            true
        } else {
            stopped_processes
        }
    }
    pub fn stop_all(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.stop_goal_outages();
        self.mcp.stop_all();
        // The test browsers the agent's commands opened end with the app.
        pack::close_browsers(None);
        self.compaction.stop_all(self);
        self.processes.stop_all();
        for r in lock(&self.runs).values() {
            r.interrupt();
        }
    }
    /// The end of `RESTART_BACKEND`, after [`Self::stop_all`]: once the turns it interrupted have
    /// ended, as at a closing app (their goals stay working), turns and goals run again. Without this
    /// the closing flag outlived the restart, and every goal set afterwards stopped after its first
    /// turn without being checked. A run that is still ending after the wait sees no closing app, and
    /// its goal pauses as at Stop.
    pub async fn finish_restart(&self) {
        let waited = std::time::Instant::now();
        while !lock(&self.runs).is_empty() && waited.elapsed() < RESTART_RUNS_WAIT {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        self.stopping.store(false, Ordering::SeqCst);
    }
    /// Tell a chat's windows its background process list changed.
    pub fn push_processes(&self, session: &str) {
        let payload = self.processes.payload(session);
        self.sessions
            .broadcast_to_session(session, MessageType::NATIVE_PROCESSES, payload, None);
    }

    /// `list_processes`, `read_process_output` and `stop_process`: no approval, the
    /// chat's own supervisor only.
    async fn process_tool(
        &self,
        turn: &Turn,
        journal: &Arc<Mutex<store::Journal>>,
        run: &str,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let args = &tools::repair_arguments(name, args);
        let object = args.as_object().ok_or("Tool arguments must be an object")?;
        let allowed: &[&str] = match name {
            "list_processes" => &[],
            "read_process_output" => &["processId", "cursor"],
            _ => &["processId"],
        };
        if object.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err("Unknown tool argument".into());
        }
        let process_id = || -> Result<&str, String> {
            args.get("processId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "processId must be a non-empty string".to_owned())
        };
        match name {
            "list_processes" => {
                self.reconcile_processes(journal, run)?;
                Ok(json!({"processes": self.processes.list(&turn.session_id)}))
            }
            "read_process_output" => {
                let cursor = match args.get("cursor") {
                    Some(value) => value
                        .as_u64()
                        .ok_or("cursor must be a non-negative integer")?,
                    None => 0,
                };
                let output = lock(journal).dir.join("output");
                self.processes
                    .read_or_saved(&turn.session_id, Some(&output), process_id()?, cursor)
            }
            _ => {
                let value = self.processes.stop(&turn.session_id, process_id()?)?;
                self.push_processes(&turn.session_id);
                Ok(value)
            }
        }
    }

    /// A process a previous run started is gone. The journal says so once, so it
    /// never claims a process of a dead app run is still running.
    fn reconcile_processes(
        &self,
        journal: &Arc<Mutex<store::Journal>>,
        run: &str,
    ) -> Result<(), String> {
        let (started, ended) = {
            let owner = lock(journal);
            let mut started = Vec::new();
            let mut ended = HashSet::new();
            for record in owner.of_kinds(&["process_started", "process_ended"]) {
                let event = &record["event"];
                let Some(id) = event["processId"].as_str() else {
                    continue;
                };
                match event["type"].as_str() {
                    Some("process_started") => {
                        started.push((id.to_owned(), event["command"].clone()))
                    }
                    Some("process_ended") => {
                        ended.insert(id.to_owned());
                    }
                    _ => {}
                }
            }
            (started, ended)
        };
        for (id, command) in started {
            if ended.contains(&id) || self.processes.contains(&id) {
                continue;
            }
            self.emit(
                journal,
                run,
                json!({
                    "type": "process_ended",
                    "processId": id,
                    "command": command,
                    "exitCode": null,
                    "stopped": false,
                    "reason": "app_restart",
                    "bytes": 0,
                }),
                None,
            )?;
        }
        Ok(())
    }
    pub fn set_mode(&self, id: &str, mode: &str) -> bool {
        let current = lock(&self.runs).get(id).cloned();
        if let Some(r) = current {
            if r.child.is_some() {
                return false;
            }
            *lock(&r.mode) = mode.into();
            // A goal goes on in this mode after a crash too; one that cannot be saved pauses it.
            self.record_goal_mode(&r.journal, &r.id, mode);
            if mode == "plan" {
                if let Some(group) = lock(&r.group).clone() {
                    for id in group.ids() {
                        if let Ok(child) = group.child(&id) {
                            if let Some(child_run) = lock(&self.runs).get(&child.session_id) {
                                if let Some(p) = lock(&child_run.pending).take() {
                                    let _ = p.sender.send(Decision::default());
                                }
                            }
                        }
                    }
                }
            }
            true
        } else {
            false
        }
    }
    pub fn answer(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        approved: bool,
    ) -> Result<(), String> {
        self.answer_scoped(id, run, request, call, approved, false)
    }
    /// `session` remembers this exact grant for the rest of the conversation.
    pub fn answer_scoped(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        approved: bool,
        session: bool,
    ) -> Result<(), String> {
        self.answer_inner(
            id,
            PermissionAnswer {
                always: false,
                run,
                request,
                call,
                approved,
                session,
                network: false,
                rule: None,
                reason: None,
                secret: None,
            },
            false,
        )
    }
    /// The command card's answer: the ordinary decision plus the optional per-run network grant and
    /// the optional prefix rule the user typed.
    pub(crate) fn answer_with_fields(
        &self,
        id: &str,
        answer: PermissionAnswer<'_>,
    ) -> Result<(), String> {
        self.answer_inner(id, answer, false)
    }
    fn answer_inner(
        &self,
        id: &str,
        answer: PermissionAnswer<'_>,
        child_allowed: bool,
    ) -> Result<(), String> {
        let PermissionAnswer {
            run,
            request,
            call,
            approved,
            session,
            always,
            network,
            rule,
            reason,
            secret,
        } = answer;
        let runs = lock(&self.runs);
        let r = runs
            .get(id)
            .ok_or("This native turn is no longer running.")?;
        if r.child.is_some() && !child_allowed {
            return Err("Answer owned child permissions from the exact parent task control".into());
        }
        if r.id != run || r.cancel.load(Ordering::SeqCst) {
            return Err("This native permission request is stale.".into());
        }
        let mut pending = lock(&r.pending);
        let Some(current) = pending
            .as_ref()
            .filter(|p| p.request == request && p.call == call)
        else {
            return Err("This native permission request is stale.".into());
        };
        // A question is answered by what the user chose, through `answer_question`; here it can
        // only be declined.
        if approved && lock(&self.questions).contains_key(request) {
            return Err("A question needs its answers.".into());
        }
        // Moving a message hands the window what to send in the new chat, which only
        // `answer_offer` does; here an offer can only be declined, which keeps the message here.
        if approved && lock(&self.offers).contains_key(request) {
            return Err("A new chat is opened from its card.".into());
        }
        // The plan the user approves is checked and handed over by `answer_task_plan`; here a plan
        // can only be rejected.
        if approved && lock(&self.task_plans).contains_key(request) {
            return Err("A plan is approved with the plan from its card.".into());
        }
        let mut decision = Decision {
            approved,
            session,
            network,
            reason: reason
                .filter(|reason| !approved && !reason.trim().is_empty())
                .map(|reason| reason.chars().take(MAX_DECLINE_REASON).collect()),
            rule: None,
            rule_all_chats: false,
            always: false,
            answers: None,
            secret: None,
        };
        // Keeping an approval for every chat is only for the identity the card showed, and only
        // for an approval.
        if always {
            if !decision.approved {
                return Err("A declined request cannot be kept for every chat.".into());
            }
            if current.saved.is_none() {
                return Err("This approval cannot be kept for every chat.".into());
            }
            decision.always = true;
        }
        // A value goes only to a card that asked for one, and a card that asked for one is approved
        // only with a value. A refusal leaves the card open for the user to correct.
        if current.secret {
            if approved {
                decision.secret = Some(secrets::SecretValue::new(secret.unwrap_or_default())?);
            }
        } else if secret.is_some() {
            return Err("This request does not take a secret value.".into());
        }
        // A rule binds only to the command this exact request is about, and only as one of its
        // whole-word prefixes. The user may widen a proposal to the program alone; they may never
        // create a rule for a command they have not been shown.
        if let Some((prefix, all_chats)) = rule {
            if !decision.approved {
                return Err("A declined request cannot create a rule.".into());
            }
            let template = current
                .command
                .as_ref()
                .ok_or("Only a command approval can create a prefix rule.")?;
            let prefix = prefix.trim();
            let (Some(rule_words), Some(command_words)) = (
                policy::prefix_words(prefix),
                policy::rule_command_words(&template.command, &template.shell),
            ) else {
                return Err(
                    "A rule prefix must be plain words and the command must be one simple command."
                        .into(),
                );
            };
            if rule_words.len() > command_words.len()
                || !rule_words
                    .iter()
                    .zip(&command_words)
                    .all(|(rule, command)| rule == command)
            {
                return Err("A rule must be a prefix of the command it is created from.".into());
            }
            if let Some(reason) = policy::rule_prefix_refusal(prefix) {
                return Err(reason);
            }
            decision.rule = Some(policy::CommandRule {
                id: uuid::Uuid::new_v4().to_string(),
                shell: template.shell.clone(),
                prefix: prefix.to_owned(),
                roots: template.roots.clone(),
                environment_sha256: template.environment_sha256.clone(),
            });
            decision.rule_all_chats = all_chats;
        }
        pending
            .take()
            .unwrap()
            .sender
            .send(decision)
            .map_err(|_| "This native permission request is stale.".into())
    }
    pub(crate) fn granted(&self, session: &str, kind: &GrantKind<'_>, roots: &[PathBuf]) -> bool {
        lock(&self.grants)
            .get(session)
            .is_some_and(|grants| grants.allows(kind, roots))
    }
    fn session_rule(
        &self,
        session: &str,
        context: &policy::RuleContext<'_>,
    ) -> Option<policy::CommandRule> {
        lock(&self.grants).get(session).and_then(|grants| {
            grants
                .rules
                .iter()
                .find(|rule| policy::rule_matches(rule, context))
                .cloned()
        })
    }
    fn remember_rule(&self, session: &str, rule: policy::CommandRule, roots: &[PathBuf]) {
        lock(&self.grants)
            .entry(session.to_owned())
            .or_default()
            .allow_rule(rule, roots);
    }
    fn remember(&self, session: &str, kind: &GrantKind<'_>, roots: &[PathBuf]) {
        lock(&self.grants)
            .entry(session.to_owned())
            .or_default()
            .allow(kind, roots);
    }
    /// Forget everything this chat remembered as allowed, grants and chat-scoped command rules:
    /// the next call asks again. Nothing about the chat's history changes.
    pub fn clear_grants(&self, session: &str) {
        lock(&self.grants).remove(session);
    }
    /// What this chat remembers as allowed, in memory only (the readable parts: command keys are
    /// digests, so they are only counted).
    pub fn chat_grants(&self, session: &str) -> Value {
        lock(&self.grants)
            .get(session)
            .map(SessionGrants::view)
            .unwrap_or_else(|| SessionGrants::default().view())
    }
    fn publish_budget(&self, session: &str, budget: &crate::chat::context_budget::ContextBudget) {
        self.sessions.broadcast_to_session(
            session,
            MessageType::CONTEXT_BUDGET,
            budget.view().to_payload(),
            None,
        );
    }
    fn clear_run(&self, session: &str, run: &Arc<Run>) {
        let exact = lock(&self.runs)
            .get(session)
            .is_some_and(|r| r.id == run.id);
        if !exact {
            return;
        }
        if let Some(process) = self.sessions.get_process(session) {
            let expected: Arc<dyn LiveProcess> = run.clone();
            if Arc::ptr_eq(&process, &expected) {
                self.sessions.set_process(session, None);
            }
        }
        self.sessions.set_streaming(session, false);
        self.sessions.broadcast_to_session(
            session,
            MessageType::STREAM_END,
            serde_json::Map::new(),
            None,
        );
        let mut runs = lock(&self.runs);
        if runs.get(session).is_some_and(|r| r.id == run.id) {
            runs.remove(session);
        }
    }
    /// Every journal record of a turn is written through here. The turn inspector (`turn_trace.rs`) reads
    /// the field names and types of `provider_*`, `usage`, `tool_*`, `permission_*`, `turn_ended` and the
    /// other step records: rename or retype one, and change that file and its test with it.
    fn emit(
        &self,
        journal: &Mutex<store::Journal>,
        run: &str,
        event: Value,
        provider: Option<Value>,
    ) -> Result<(), String> {
        let session_id = lock(journal).session_id.clone();
        let current = lock(&self.runs).get(&session_id).cloned();
        let uncertain = matches!(
            event["type"].as_str(),
            Some("mcp_uncertain" | "delegation_effect_uncertain")
        );
        if uncertain {
            if let Some(current) = &current {
                if let Some((group, _)) = &current.child {
                    group.latch_unsafe();
                } else if let Some(group) = current.group() {
                    group.latch_unsafe();
                }
            }
        }
        let record = {
            let mut owner = lock(journal);
            let action_name = event["name"].as_str().is_some_and(|name| {
                matches!(
                    name,
                    "edit_file"
                        | "write_file"
                        | "apply_patch"
                        | "run_command"
                        | "start_process"
                        | "stop_process"
                        | "git_add"
                        | "git_commit"
                        | "git_create_branch"
                        | "git_switch"
                        | "apply_task_result"
                ) || name.starts_with("mcp_")
            });
            let post_dispatch = event["type"] == "checkpoint_recorded"
                || (event["type"] == "tool_result"
                    && action_name
                    && event["outcome"] != "not_started"
                    && (event["isError"] != true
                        || matches!(
                            event["outcome"].as_str(),
                            Some("completed" | "error" | "unknown" | "terminated")
                        )))
                || (event["type"] == "mcp_response" && event["method"] == "tools/call");
            let record = match owner.append(run, event, provider) {
                Ok(record) => record,
                Err(error) => {
                    drop(owner);
                    if post_dispatch {
                        if let Some(current) = &current {
                            if let Some((group, child)) = &current.child {
                                group.outcome_persistence_failed(child, &error);
                            } else if let Some(group) = current.group() {
                                group.latch_unsafe();
                                let _=self.emit(journal,run,json!({"type":"delegation_effect_uncertain","toolCallId":"outcome-persistence","message":format!("A native outcome could not be saved after dispatch. Inspect before acting; no replay. {error}")}),None);
                            }
                        }
                    }
                    return Err(error);
                }
            };
            self.sessions.broadcast_to_session(
                record["sessionId"].as_str().unwrap(),
                MessageType::ENGINE_EVENT,
                record.as_object().unwrap().clone(),
                None,
            );
            record
        };
        if let Some(current) = &current {
            if let Some((group, child)) = &current.child {
                group.observe(child, &record)?;
            } else if uncertain {
                if let Some(group) = current.group() {
                    group.cancel_all();
                }
            }
            // A root request of a run with tasks writes no copy of its group: the group's usage is
            // counted when it is read (`Group::snapshot`), and the task board asks for it again at
            // the request's own record.
        }
        // A root turn's own card counts on its queue entry as a child's does, so the rail shows a
        // chat that waits for the user after its window moved to another one.
        if let Some(current) = current
            .as_ref()
            .filter(|current| current.child.is_none() && current.id == run)
        {
            let pending = match record["event"]["type"].as_str() {
                Some("permission_requested") => Some(1),
                Some("permission_resolved") => Some(0),
                _ => None,
            };
            if let Some(pending) = pending {
                self.tasks
                    .limiter()
                    .set_native_pending(&session_id, &current.task_id, pending);
            }
        }
        // Every card sets its pending request before it raises the event, so this answers all of them.
        if record["event"]["type"] == "permission_requested" {
            if let Some((reason, current)) = self.unattended.get().zip(current.as_ref()) {
                self.emit(
                    journal,
                    run,
                    question::unattended_decline(&record["event"]),
                    None,
                )?;
                if let Some(pending) = lock(&current.pending).take() {
                    let _ = pending.sender.send(Decision {
                        reason: Some(reason.clone()),
                        ..Decision::default()
                    });
                }
            }
        }
        if record["event"]["type"] == "checkpoint_restore_finished" {
            let meta: Value = serde_json::from_slice(
                &std::fs::read(lock(journal).dir.join("metadata.json"))
                    .map_err(|_| "Native notice metadata unavailable")?,
            )
            .map_err(|_| "Native notice metadata invalid")?;
            if meta.get("delegation").is_some() {
                self.mirror_native_child_notice(
                    meta["cwd"]
                        .as_str()
                        .ok_or("Native notice workspace invalid")?,
                    &session_id,
                    &record,
                )?;
            }
        }
        Ok(())
    }
    pub async fn execute(self: &Arc<Self>, turn: Turn, task_id: &str) -> Result<(), String> {
        self.execute_owned(turn, task_id, None).await
    }
    fn execute_owned<'a>(
        self: &'a Arc<Self>,
        mut turn: Turn,
        task_id: &'a str,
        child: Option<(Arc<delegation::Group>, Arc<delegation::Child>)>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let _awake = child.is_none().then(|| self.awake.hold());
            // Whether the office counts this turn's tokens: not a schedule's turn, the goal it set
            // or the tasks it delegates (`office::usage`). Held to the end of the turn.
            let office = crate::office::usage::enter_turn(
                &turn.session_id,
                &turn.message_id,
                turn.origin,
                child.as_ref().map(|(group, _)| group.root_session.as_str()),
            );
            turn.roots = tools::paths::canonical_roots(&turn.roots)?;
            if child.is_none() {
                self.reconcile_native_delegation(&turn.working_dir, &turn.session_id)?;
                // An open merge's worktree stays one of the lead's folders until it is brought in.
                merge::lead_roots(self, &turn.working_dir, &turn.session_id, &mut turn.roots);
            }
            let operation = match turn.operation.take() {
                Some(guard) => guard,
                None => self
                    .checkpoints
                    .reserve_run(&turn.session_id, &turn.roots)?,
            };
            let _operation = if let Some((_, owned_child)) = &child {
                *lock(&owned_child.operation) = Some(operation);
                None
            } else {
                Some(operation)
            };
            #[cfg(test)]
            {
                let hook = lock(&self.before_run_registered).remove(&turn.session_id);
                if let Some((entered, release)) = hook {
                    let _ = entered.send(());
                    let _ = release.await;
                }
            }
            let activation = lock(&self.admission);
            self.checkpoints
                .reconcile(self, &turn.working_dir, &turn.session_id, &turn.roots)?;
            if child.is_none() {
                self.store
                    .ensure_root(&turn.working_dir, &turn.session_id)?;
            }
            let profile = match &child {
                Some((_, child)) => child.profile.clone(),
                None => Arc::new(self.profile_for(&turn.working_dir, &turn.session_id)?),
            };
            let has_image = turn
                .attachments
                .iter()
                .any(|attachment| attachment["type"] == "image");
            if has_image && profile.public["imageInput"] != true {
                return Err(
                    "Enable image input in the AI Bridge provider settings before attaching images."
                        .into(),
                );
            }
            check_image_sizes(&turn.attachments)?;
            // All that can fail about an attachment happens before the journal hears of this turn,
            // while a failure is still a refused send: a turn that never started leaves no record.
            // The journal gets what was stored; the turn keeps what was sent, which is what an
            // offer of a new chat hands back.
            let attachments =
                self.resolve_team_attachments(&turn.working_dir, &turn.attachments)?;
            let stored = save_attachments(
                &self.store.directory(&turn.working_dir, &turn.session_id)?,
                &attachments,
            )?;
            let journal = match &child {
                Some((_, child)) => child.journal.clone(),
                None => self.store.shared(&turn.working_dir, &turn.session_id)?,
            };
            let run = Arc::new(Run {
                id: child
                    .as_ref()
                    .map(|(_, c)| c.run_id.clone())
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                journal: journal.clone(),
                cancel: child
                    .as_ref()
                    .map(|(_, c)| c.cancel.clone())
                    .unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
                pending: Mutex::new(None),
                mode: Arc::new(Mutex::new(
                    turn.mode
                        .clone()
                        .unwrap_or_else(|| "ask_before_edit".into()),
                )),
                read_only: child.as_ref().is_some_and(|(_, c)| c.read_only),
                parent_mode: child
                    .as_ref()
                    .and_then(|(g, _)| g.root.upgrade().map(|r| r.mode.clone())),
                task_id: task_id.into(),
                group: Mutex::new(None),
                child: child.clone(),
                requests: std::sync::atomic::AtomicU64::new(0),
                budget_exhausted: AtomicBool::new(false),
                limiter: self.tasks.limiter().clone(),
                done: AtomicBool::new(false),
                steered: AtomicBool::new(false),
                rule_notice: AtomicBool::new(false),
                secrets: secrets::Vault::default(),
                touched_dirs: Arc::new(Mutex::new(HashSet::new())),
                read_files: Arc::default(),
                merge_root: Mutex::new(None),
                opening: checkpoints::workspace::Opening::default(),
            });
            lock(&self.runs).insert(turn.session_id.clone(), Arc::clone(&run));
            drop(activation);
            // A Stop between the queue starting this turn and the line above had no run to
            // interrupt, and the queue kept it as a stop of this task. Stop marks the task before
            // it looks for the run, so one of the two sides always sees the other.
            if self.tasks.limiter().cancelled(task_id) {
                run.interrupt();
            }
            let _lifecycle = Lifecycle {
                runtime: self,
                session: &turn.session_id,
                run: Arc::clone(&run),
            };
            if child.is_none() {
                self.sessions
                    .set_process(&turn.session_id, Some(run.clone()));
                self.sessions.set_streaming(&turn.session_id, true);
                self.sessions.broadcast_to_session(
                    &turn.session_id,
                    MessageType::STREAM_START,
                    serde_json::Map::new(),
                    None,
                );
            }
            if self.tasks.limiter().get(task_id).is_some() {
                self.tasks
                    .limiter()
                    .set_native(
                        &turn.session_id,
                        task_id,
                        crate::tasks::types::NativeTaskRelationship {
                            runtime_id: "native".into(),
                            root_session_id: child
                                .as_ref()
                                .map(|(g, _)| g.root_session.clone())
                                .unwrap_or_else(|| turn.session_id.clone()),
                            root_run_id: child
                                .as_ref()
                                .map(|(g, _)| g.root_run.clone())
                                .unwrap_or_else(|| run.id.clone()),
                            native_task_id: child.as_ref().map(|(_, c)| c.task_id.clone()),
                            pending_permission_count: Some(0),
                        },
                        child.as_ref().map(|(g, _)| g.limiter_group()),
                    )
                    .map_err(|e| e.0)?;
            }
            let journal_watch = JournalWatch::start(
                self.sessions.clone(),
                turn.session_id.clone(),
                Arc::downgrade(&journal),
            );
            use futures_util::FutureExt;
            let result = std::panic::AssertUnwindSafe(crate::office::usage::in_turn(
                office.counts(),
                Box::pin(self.run_loop(&turn, &stored, &run, &journal, &profile)),
            ))
            .catch_unwind()
            .await
            .unwrap_or_else(|_| Err("Native model loop panicked; execution stopped".into()));
            // A parent reads what its children left from their journal files. A stopped turn gives a
            // refusing disk one grace for all the waits of its ending, not one each.
            let mut grace = JOURNAL_GRACE;
            journal_settled(&run.cancel, &journal, &mut grace).await;
            if let Some(group) = run.group() {
                if result.is_err() || run.cancel.load(Ordering::SeqCst) {
                    group.drain().await;
                } else {
                    let _ = group.join(&group.ids(), true).await;
                }
            }
            let goal_turn = if child.is_none() {
                self.goal_after_turn(&turn, &run, &journal, &profile, &result)
                    .await
            } else {
                None
            };
            if child.is_none() && self.config.simulation().is_none() {
                let (dir, seq) = {
                    let j = lock(&journal);
                    let seq = j.records.last().and_then(|r| r["seq"].as_u64());
                    (j.dir.clone(), seq.unwrap_or(0))
                };
                // A turn that ran no tool that changes files never waited for its opening snapshot.
                run.opening.close(run.cancel.load(Ordering::SeqCst)).await;
                let phase = checkpoints::workspace::Phase::After;
                let pruned = checkpoints::workspace::take(
                    &dir,
                    &turn.session_id,
                    &run.id,
                    seq,
                    phase,
                    &turn.roots,
                )
                .await;
                if let Some(event) = pruned {
                    let _ = self.emit(&journal, &run.id, event, None);
                }
            }
            let cancelled = run.cancel.load(Ordering::SeqCst);
            let status = if cancelled {
                "cancelled"
            } else if result.is_ok() && run.budget_exhausted.load(Ordering::SeqCst) {
                "budget_exhausted"
            } else if result.is_ok() {
                "completed"
            } else {
                "failed"
            };
            // A run that failed before its `turn_started` has no turn to end: a `turn_ended` there
            // would belong to nothing, and the journal would never open again.
            let started = lock(&journal)
                .of_kind("turn_started")
                .rev()
                .any(|record| record["runId"] == run.id.as_str());
            if let (Err(error), false) = (&result, cancelled) {
                if started {
                    let _ = self.emit(
                        &journal,
                        &run.id,
                        json!({"type":"error","message":error}),
                        None,
                    );
                } else {
                    self.sessions.broadcast_to_session(
                        &turn.session_id,
                        MessageType::SERVICE_ERROR,
                        json!({"error":error}).as_object().unwrap().clone(),
                        None,
                    );
                }
            }
            let group_ended = run
                .group()
                .map(|group| group.finish(status))
                .unwrap_or(Ok(()));
            // The windows read `turn_ended` as the end of the turn, so it is said only once what came
            // before it is on disk; and the turn lets go of the chat only once it is on disk itself.
            // After Stop, what the grace leaves held stays on the journal line.
            journal_settled(&run.cancel, &journal, &mut grace).await;
            let ended = if started {
                self.emit(
                    &journal,
                    &run.id,
                    json!({"type":"turn_ended","status":status}),
                    None,
                )
            } else {
                Ok(())
            };
            journal_settled(&run.cancel, &journal, &mut grace).await;
            journal_watch.finish(&journal);
            lock(&run.pending).take();
            self.clear_run(&turn.session_id, &run);
            if child.is_none() {
                lock(&self.groups).remove(&(lock(&journal).dir.clone(), run.id.clone()));
            }
            drop(_operation);
            run.done.store(true, Ordering::SeqCst);
            if child.is_none() {
                self.tasks.limiter().release(
                    &turn.session_id,
                    if cancelled {
                        Outcome::Cancelled
                    } else if result.is_ok() && group_ended.is_ok() && ended.is_ok() {
                        Outcome::Completed
                    } else {
                        Outcome::Failed
                    },
                    Some(task_id),
                );
                let mode = Some(lock(&run.mode).clone());
                match goal_turn {
                    Some(goal::GoalNext::Turn(content)) => self.enqueue_goal_turn(
                        &turn.working_dir,
                        &turn.session_id,
                        turn.roots.clone(),
                        mode,
                        content,
                    ),
                    Some(goal::GoalNext::Wait(error)) => self.wait_for_provider(
                        &turn.working_dir,
                        &turn.session_id,
                        turn.roots.clone(),
                        mode,
                        &error,
                    ),
                    None => {}
                }
            }
            result.and(group_ended).and(ended)
        })
    }
    async fn run_loop(
        self: &Arc<Self>,
        turn: &Turn,
        stored: &[Value],
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        profile: &Arc<config::Profile>,
    ) -> Result<(), String> {
        let emit = |event, raw| self.emit(journal, &run.id, event, raw);
        let interrupted = {
            let j = lock(journal);
            j.last_of("turn_started")
                .filter(|(at, started)| {
                    // Its end, if it has one, comes after it.
                    !j.of_kind("turn_ended")
                        .rev()
                        .take_while(|ended| ended["seq"].as_u64() > j.records[*at]["seq"].as_u64())
                        .any(|ended| ended["runId"] == started["runId"])
                })
                .and_then(|(_, r)| r["runId"].as_str())
                .map(str::to_owned)
        };
        if let Some(old_run) = interrupted {
            self.settle_interrupted(journal, &old_run)?;
            self.emit(journal,&old_run,json!({"type":"error","code":"previous_run_interrupted","message":"The previous run was interrupted. Tool outcomes may be unknown; mutations will not be replayed."}),None)?;
            self.emit(
                journal,
                &old_run,
                json!({"type":"turn_ended","status":"cancelled"}),
                None,
            )?;
        }
        if lock(journal).records.is_empty() {
            emit(json!({"type":"session_started"}), None)?;
        }
        // A plugin that changed goes first, with the MCP servers it made. A server it took away
        // takes its kept processes with it.
        let notices = self.plugins.reconcile(&self.mcp.config);
        self.mcp.retire_removed();
        for notice in notices {
            let known = noticed(journal, &notice);
            if !known {
                emit(json!({"type":"hook_notice","message":notice}), None)?;
            }
        }
        // Parsed once per turn start, from one read of the bytes the grant digest was computed on.
        let hookset = self.hooks.for_turn();
        let new_chat = lock(journal).of_kind("turn_started").next().is_none();
        let mut started = json!({"type":"turn_started","messageId":turn.message_id,"content":turn.content,"attachments":stored});
        let headless = self.unattended.get().map(|_| "headless");
        if let Some(origin) = turn.origin.or(headless) {
            started["origin"] = json!(origin);
        }
        if let Some(policy) = self.headless_policy().filter(|_| run.child.is_none()) {
            started["commandLine"] = policy.journaled();
        }
        emit(started, None)?;
        hand_over_message(
            self.queue_keeper.get().and_then(std::sync::Weak::upgrade),
            turn,
            run,
            journal,
        );
        if run.child.is_none() {
            // Every window hears that the chat moved, as at the end of a Claude Code turn: a chat
            // the core started itself (a scheduled message) is in no window's list until then.
            self.sessions.broadcast_to_all(
                MessageType::SESSIONS_UPDATED,
                crate::sessions::updated::upsert_payload(&turn.session_id, &turn.working_dir),
            );
        }
        if run.child.is_none() && !run.plan_mode() && self.config.simulation().is_none() {
            let (dir, seq) = {
                let j = lock(journal);
                let seq = j.records.last().and_then(|r| r["seq"].as_u64());
                (j.dir.clone(), seq.unwrap_or(0))
            };
            // A snapshot may take seconds in a large folder, so it is taken beside the turn: the
            // first model request goes out at once, and the first tool that may change a file
            // waits for it (`Opening`). A turn stopped before this point changed nothing, so it
            // takes none and has none to close.
            cancelled(run)?;
            run.opening.start(
                dir,
                turn.session_id.clone(),
                run.id.clone(),
                seq,
                turn.roots.clone(),
            );
            // A hook of the user's is their own command and may change files before any tool does.
            // The app's own plugins' hooks change none, and are on in every install: waiting for them
            // too put the whole snapshot back in front of every message.
            if hookset.users {
                run.opening.taken(&run.cancel).await?;
            }
        }
        if let Some(objective) = &turn.goal {
            emit(goal::set_event(objective), None)?;
        }
        if run.child.is_none() {
            let mode = lock(&run.mode).clone();
            self.record_goal_mode(journal, &run.id, &mode);
        }
        // One notice per distinct text per chat: a broken or disabled file never fails a chat, and
        // the second chat of the same file is told too.
        if let Some(notice) = &hookset.notice {
            let already = noticed(journal, notice);
            if !already {
                emit(json!({"type":"hook_notice","message":notice}), None)?;
            }
        }
        if run.child.is_none() {
            // Results a closed run left that cannot be vouched for stay out of the context, and the
            // chat goes on without them; the child's own journal keeps them. Each reason is said
            // once, not at every turn.
            let refused = match self.recover_native_results(
                &turn.working_dir,
                &turn.session_id,
                &run.id,
                journal,
            ) {
                Ok(refused) => refused,
                Err(error) => vec![error],
            };
            for error in refused {
                let message = format!(
                    "Results of an earlier delegated task were not brought into this chat: {error}"
                );
                let said = noticed(journal, &message);
                if !said {
                    emit(json!({"type":"hook_notice","message":message}), None)?;
                }
            }
        }
        let command_env_names = profile.public["commandEnv"]
            .as_array()
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let hook_context = hooks::apply::HookContext {
            journal,
            run,
            hooks: &hookset,
            session_id: &turn.session_id,
            workspace: &turn.roots[0],
            credential_env: profile.public["environmentVariable"]
                .as_str()
                .filter(|_| profile.public["credentialSource"] == "environment"),
            command_env: &command_env_names,
            permission_mode: if run.plan_mode() {
                "plan"
            } else if run.bypass() {
                "bypassPermissions"
            } else {
                "default"
            },
        };
        // `SessionStart` is the first turn of a chat in this app run, and root-only. Enabling hooks
        // mid-session still gives that chat its start hook, so it is only consumed when it ran.
        let session_starts = run.child.is_none()
            && hookset.enabled
            && lock(&self.hook_sessions).insert(turn.session_id.clone());
        let session_start = async {
            if session_starts {
                let source = if new_chat { "startup" } else { "resume" };
                self.hook_session_start(&hook_context, source).await;
            }
        };
        // A command of the user's may set up what a server needs, so it runs first. The hooks of the
        // app's own plugins run beside the servers' start (below).
        let session_start = if hookset.users {
            session_start.await;
            None
        } else {
            Some(session_start)
        };
        let turn_seq = lock(journal).records.last().unwrap()["seq"]
            .as_u64()
            .unwrap();
        let plan_mode = run.plan_mode();
        // Read once for the request's tool set and prompt. A turn that starts while search is off
        // never sees the tool; each call re-reads the setting so a turn cannot run it after the
        // user turns it off.
        let web_search_on = self.web_search.search().is_some();
        // Read once for the tool texts and the prompt; each command reads it again when it is
        // prepared, and its card says which one it is.
        let command_sandbox = crate::native::sandbox::enabled(&self.data_dir);
        // Read once a turn, so the prompt's prefix stays the same through it.
        let response_language =
            prompt::response_language(&self.data_dir, &self.claude_config_dir).await;
        let folderless = run.child.is_none()
            && turn.roots.len() == 1
            && crate::projects::working_dir::is_same_working_dir(
                &turn.working_dir,
                &self.chat_dir.to_string_lossy(),
            );
        // `search_code`, when the chat's provider profile names an embedding model and the chat has a
        // project. A child reads the vectors of the folder its work tree was copied from. The index is
        // brought up to date beside the turn, so the first search finds most of it there; a child's
        // work tree is read only when the child searches.
        let code_search = (!folderless)
            .then(|| tools::code_search::Embedder::for_profile(profile))
            .flatten()
            .map(|embedder| tools::code_search::Search {
                index: Arc::clone(&self.code_index),
                embedder: Arc::new(embedder),
                source: run
                    .child
                    .as_ref()
                    .and_then(|(_, child)| child.worktree.as_ref())
                    .map(|worktree| PathBuf::from(&worktree.source_cwd)),
            });
        if let Some(search) = code_search.as_ref().filter(|_| run.child.is_none()) {
            self.code_index.warm(search, &turn.roots);
        }
        // Which memory this turn reads and writes: the folders of its environment, each by its own
        // identity. A delegated child reads its parent's folders, never the worktree it runs in. A
        // console run has no memory.
        let memory_on = self.headless_policy().is_none();
        let memory_scope = {
            let source = run
                .child
                .as_ref()
                .and_then(|(_, child)| child.worktree.as_ref())
                .map(|worktree| vec![PathBuf::from(&worktree.source_cwd)]);
            self.memory
                .scope(source.as_deref().unwrap_or(turn.roots.as_slice()))
        };
        // Recall by topic: the vectors the turn's folders lack are made beside the turn, and the
        // user's message gets one embedding request, which only the first request waits for, and
        // briefly. A delegated child has no message of the user's to match.
        let turn_topics = code_search
            .as_ref()
            .filter(|_| run.child.is_none() && memory_on)
            .and_then(|search| {
                self.topics_beside_turn(
                    &search.embedder,
                    &memory_scope,
                    &turn.content,
                    tokio::time::Instant::now(),
                )
            });
        let sampling = mcp::sampling::Context {
            runtime: Arc::clone(self),
            run: Arc::clone(run),
            journal: Arc::clone(journal),
            profile: Arc::clone(profile),
        };
        // A child's connections end with its run: it is short, it may run in a worktree of its own,
        // and several run at once.
        let code_mode = mcp::code_mode::for_chat(&lock(journal).records, self.mcp.code_mode_on());
        let mut record = |event| emit(event, None);
        if self.mcp.warm_due() {
            self.warm_app_servers();
        }
        let connecting = self.mcp.connect_chat(
            run.child.is_none().then_some(mcp::TurnChat {
                id: &turn.session_id,
                code_mode,
            }),
            &turn.roots,
            mcp::ToolsetScope {
                plan: plan_mode,
                web_search: run.child.is_none() && web_search_on,
                code_search: code_search.is_some(),
                delegated: run.child.is_some(),
                command_sandbox,
            },
            run.cancel.clone(),
            Some(&sampling),
            &mut record,
        );
        let mut clients = match session_start {
            Some(session_start) => tokio::join!(session_start, connecting).1?,
            None => connecting.await?,
        };
        // A delegated child never controls the screen, and plan mode only reads. Read once for the
        // tool set; each call checks the setting again, so turning it off refuses the next call and
        // closes the connection at the next step.
        let mut computer_use = run.child.is_none() && !plan_mode && self.mcp.computer_use_on();
        let text_only = {
            let model = profile.public["model"].as_str().unwrap_or("");
            profile.public["imageInput"] != true || self.mcp.text_only_model(model)
        };
        // A root chat's rarely used tools wait until it loads them (`tool_groups`), and the screen's
        // helper program starts only then: a turn that never looks at the screen starts none.
        let defer_tools = run.child.is_none() && self.defer_tools_on();
        let loaded_groups = if defer_tools {
            tool_groups::loaded_in(&lock(journal).records, &turn.attachments)
        } else {
            std::collections::BTreeSet::new()
        };
        let screen_waits =
            computer_use && defer_tools && !loaded_groups.contains(tool_groups::SCREEN);
        if screen_waits {
            computer_use = false;
        }
        if computer_use {
            if let Err(error) = self
                .mcp
                .connect_computer_use(
                    &mut clients,
                    &turn.roots,
                    text_only,
                    run.cancel.clone(),
                    &mut |event| emit(event, None),
                )
                .await
            {
                if run.cancel.load(Ordering::SeqCst) {
                    self.mcp.release(&mut clients).await;
                    return Err(error);
                }
                // The helper that could not start costs this turn its screen tools, not the turn.
                computer_use = false;
                emit(json!({"type":"hook_notice","message":error}), None)?;
            }
        }
        // The turn's own stop is not handed to its servers: a change to one of them (edited, turned
        // off, removed) cost the whole turn, every other server's work with it. Each request watches
        // only its own server instead (before it is sent, while its card waits and while it runs).
        let result=async {
        if run.child.is_none() {
            // A broken agent file leaves that agent out and is said once per chat; it never fails one.
            let (agents, agent_notice) = self.agents.for_delegation(Some(std::path::Path::new(&turn.working_dir)));
            if let Some(notice) = agent_notice {
                let already = noticed(journal, &notice);
                if !already {
                    emit(json!({"type":"hook_notice","message":notice}), None)?;
                }
            }
            // Memory is the user's, so a delegated child and a console run have no tools for it. A file
            // that cannot be read is said once per chat, like a broken agent file.
            if self.headless_policy().is_none() {
                match self.memory.active_state() {
                    Ok(true) => clients.snapshot.definitions.extend(memory::definitions()),
                    Ok(false) => {}
                    Err(notice) => {
                        let already = noticed(journal, &notice);
                        if !already {
                            emit(json!({"type":"hook_notice","message":notice}), None)?;
                        }
                    }
                }
            }
            // The Jira and Bitbucket tools, for the products that are connected now. They use the
            // user's own token, which stays here; each one that changes something asks on a card.
            // Since 2026-11-26 the requests carry two tools that find and call them
            // (`atlassian_tools`, `atlassian_run`) and the turn keeps the tools themselves.
            if let Some((atlassian, _)) = self.atlassian.get() {
                let catalogue = crate::atlassian::agent_tools::definitions(atlassian);
                clients.snapshot.definitions.extend(crate::atlassian::agent_tools::surface(&catalogue));
                clients.snapshot.hidden = catalogue;
            }
            clients.snapshot.definitions.extend(delegation::definitions_with_agents(&agents));
            // The project's earlier chats, for a root run only: a child's task comes from its parent.
            clients.snapshot.definitions.push(chat_search::definition());
            // The canvas beside the chat and the user's notes of its folder: the chat's own and the
            // user's, for a root run only, in plan mode too, since neither touches the project.
            clients.snapshot.definitions.extend(canvas::definitions());
            clients.snapshot.definitions.extend(crate::notes::tools::definitions());
            if clients.snapshot.definitions.len()>mcp::MAX_TOOLS || json!(clients.snapshot.definitions).to_string().len()>mcp::MAX_CATALOGUE {return Err("Native toolset exceeds catalogue bounds".into());}
            clients.snapshot.seal();
        }
        if let Some(agent)=run.child.as_ref().and_then(|(_,child)|child.agent.as_ref()) { delegation::narrow_to_agent(&mut clients.snapshot,agent); }
        // Every child can say what it does; an agent file's allow-list does not take that away.
        if run.child.is_some() {
            clients.snapshot.definitions.push(delegation::report::definition());
            clients.snapshot.seal();
        }
        if let Some((group,_))=&run.child { if Ok(clients.snapshot.generation.clone())!=group.mcp_generation || self.mcp.generation()!=group.mcp_generation {return Err("Child MCP authority changed during discovery".into());} }
        // A console run's `--disallowed-tools` takes tools out of every turn of its process, a
        // child's too. An entry that names no tool is said once, at the root's turn.
        if let Some(policy) = self.headless_policy() {
            if run.child.is_none() {
                let unknown = policy.unknown(&clients.snapshot);
                if !unknown.is_empty() {
                    emit(json!({"type":"hook_notice","message":format!("The command line names tools this chat does not have: {}.", unknown.join(", "))}), None)?;
                }
            }
            policy.narrow(&mut clients.snapshot);
        }
        if defer_tools {
            tool_groups::defer(&mut clients.snapshot, &loaded_groups, screen_waits);
        }
        // The toolset the next requests carry is the newest one on record: an unchanged one is not
        // written again every turn (`mcp::SNAPSHOT_REPEAT_RECORDS`).
        let snapshot = clients.snapshot.event();
        let on_record = mcp::snapshot_on_record(&lock(journal).records, &snapshot);
        if !on_record {
            emit(snapshot, None)?;
        }
        let executor = ToolExecutor::new();
        let mut seen: HashSet<String> = lock(journal)
            .of_kind("tool_call")
            .filter_map(|r| r["event"]["toolCallId"].as_str().map(str::to_owned))
            .collect();
        let mut compacted = false;
        let mut threshold_attempted = false;
        // The gateway is asked beside the turn, never in its way: a slow or failing list costs the
        // turn nothing, and what it says reaches the budget at the next model request.
        if self.config.claim_discovery(profile) {
            let runtime = Arc::clone(self);
            let id = profile.id.clone();
            tokio::spawn(async move {
                let _ = runtime.config.models(Some(&id), false).await;
            });
        }
        let budget_key = format!(
            "{}|{}|{}",
            profile.public["endpoint"].as_str().unwrap_or(""),
            profile.public["model"].as_str().unwrap_or(""),
            profile.public["contextWindow"].as_i64().unwrap_or(0)
        );
        let existing = { lock(&self.budgets).remove(&turn.session_id) };
        let mut budget = match existing {
            Some((key, budget)) if key == budget_key => budget,
            _ => {
                let mut budget = crate::chat::context_budget::ContextBudget::native(
                    profile.public["model"].as_str().unwrap_or(""),
                    profile.public["endpoint"].as_str().unwrap_or(""),
                    &self.data_dir,
                    profile.public["contextWindow"].as_i64(),
                );
                budget.load(None).await;
                budget
            }
        };
        let last_usage = {
            let journal = lock(journal);
            let summarized = journal
                .last_of("compaction_committed")
                .and_then(|(_, record)| record["seq"].as_u64());
            let last = journal
                .of_kind("usage")
                .rev()
                .take_while(|record| record["seq"].as_u64() > summarized)
                .find(|record| record["event"]["purpose"] == "chat")
                .and_then(|record| {
                    let usage = &record["event"]["usage"];
                    let prompt = usage["prompt_tokens"].as_i64()?;
                    Some((
                        prompt.max(0),
                        usage["completion_tokens"].as_i64().unwrap_or(0).max(0),
                        provider::cached_prompt_tokens(usage),
                    ))
                });
            last
        };
        budget.input_tokens = 0;
        budget.output_tokens = 0;
        budget.has_usage = false;
        budget.cached_prompt_tokens = None;
        if let Some((prompt, completion, cached)) = last_usage {
            budget.input_tokens = prompt;
            budget.output_tokens = completion;
            budget.has_usage = true;
            budget.cached_prompt_tokens = cached.map(|cached| cached as i64);
        }
        let limits = self.config.model_limits(profile);
        budget.report_limits(limits.context_window, limits.max_output);
        budget.set_working_budget(Some(config::working_budget(&profile.public)));
        self.sessions.broadcast_to_session(
            &turn.session_id,
            MessageType::CONTEXT_BUDGET,
            budget.view().to_payload(),
            None,
        );
        let mut last_prompt: Option<PromptKey> = None;
        // The user's message is looked at once a turn for entries of memory it names.
        let mut memory_message_read = false;
        let mut rules_noticed = run.child.is_some();
        let mut delivered_rules: HashSet<String> = HashSet::new();
        let mut rules_truncated = false;
        let mut prompt_submitted = false;
        lock(&run.touched_dirs).extend(prompt::delivered_dirs(&lock(journal).records));
        let mut stop_blocks = 0u8;
        let mut report_reminders = 0u32;
        // Replies that would have ended the turn too early (`early_stop`): calls written as text,
        // and whether the turn was already shown its open plan steps.
        let mut tool_text_nudges = 0u32;
        let mut plan_nudged = false;
        let mut verify_nudged = false;
        let mut title_pending = new_chat && run.child.is_none();
        let mut recovery = turn_recovery::TurnRecovery::new(self, &turn.session_id);
        // Set when a reply broke off again and the next request is to say so: the tool it was calling.
        let mut cut_note: Option<Option<String>> = None;
        // The replies in a row that did nothing but work the screen.
        let mut screen_replies = 0u32;
        let mut last_context_bytes: Option<usize> = None;
        // How far the turn's view cuts long tool results, once a summary cannot make the context fit.
        let mut trimmed_results: Option<usize> = None;
        // Read once per turn: the installed skills do not change mid-turn, and a stable block keeps
        // the provider prefix cache useful.
        let (skills, skipped_skills) = self.skills.for_prompt();
        // A turn has no limit of its own: a user may leave it running for days, and Stop ends it. A
        // profile's older `requestBudget` stays in its file and limits nothing.
        loop {
            let requests = run.requests.fetch_add(1, Ordering::SeqCst) + 1;
            // A console run's `--max-turns` bounds the model requests of each root turn. The turn
            // ends where it is, as `budget_exhausted`; the next message goes on from there.
            if let Some(max) = self
                .headless_policy()
                .and_then(|policy| policy.max_turns)
                .filter(|max| run.child.is_none() && requests > *max)
            {
                emit(
                    json!({"type":"turn_budget_exhausted","message":format!("The run's --max-turns {max} was reached before the model finished.")}),
                    None,
                )?;
                run.budget_exhausted.store(true, Ordering::SeqCst);
                return Ok(());
            }
            let limits = self.config.model_limits(profile);
            if budget.report_limits(limits.context_window, limits.max_output) {
                self.publish_budget(&turn.session_id, &budget);
            }
            if let Some(group)=run.group(){group.safe()?;}
            if let Some((group,_))=&run.child{group.safe()?;}
            if run.cancel.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            // What memory can hold for a refusing disk has a limit: past it the turn waits and starts
            // nothing new.
            if lock(journal).over_limit() && !journal_saved(run, journal).await {
                return Err("Cancelled".into());
            }
            // `UserPromptSubmit` runs before the turn's first model request; root-only, and a
            // block makes no request at all.
            if !prompt_submitted && run.child.is_none() {
                let blocked = self
                    .hook_user_prompt(&hook_context, &turn.content)
                    .await
                    .is_some();
                cancelled(run)?;
                if blocked {
                    // The turn's own prompt must never reach a later request: the projection
                    // leaves it (and this run's hook context) out entirely.
                    emit(
                        json!({"type":"prompt_blocked","messageId":turn.message_id}),
                        None,
                    )?;
                    return Ok(());
                }
            }
            // What a closed app run left behind is gone; the journal says so before the model is told.
            if !prompt_submitted {
                if let Err(error) = self.reconcile_processes(journal, &run.id) {
                    tracing::warn!(%error, "ended background processes could not be recorded");
                }
            }
            prompt_submitted = true;
            if run.gives_way() {
                return Ok(());
            }
            // Messages the user wrote to this running child enter its conversation here, where no tool
            // group is open, so the next request carries them after the last tool result. With no
            // request left they stay waiting: the request would fail on its budget, the model would
            // never read them, and they go back to the user when the task ends.
            if let Some((group, child)) = &run.child {
                if group.requests_left(child) {
                    group.record_steers(child, &|event| emit(event, None))?;
                }
            }
            // A server that changed since the last step is closed and the turn goes on without it.
            self.mcp
                .close_stale(&mut clients, &turn.roots, &mut |event| emit(event, None))
                .await?;
            let touched = {
                let mut dirs = lock(&run.touched_dirs).iter().cloned().collect::<Vec<_>>();
                dirs.sort();
                dirs
            };
            let project_rules = !self
                .headless_policy()
                .is_some_and(|policy| policy.no_project_rules);
            let mut prepared_prompt = prompt::build_with_skills(
                &turn.roots,
                profile.public["model"].as_str().unwrap_or(""),
                &touched,
                &skills,
                project_rules,
                command_sandbox,
                &response_language,
            );
            if folderless {
                let at = prepared_prompt.messages.len() - 1;
                prepared_prompt.messages.insert(at, json!({
                    "role": "system",
                    "content": "The user opened a general conversation without selecting a project. Respond conversationally. The working directory is shared scratch space for these chats. Inspect files or run commands only when the user asks for work that needs them."
                }));
            }
            // Ponytail's rules, at the level chosen in Settings. Part of the prefix, which is set
            // once when the context starts, so they are not repeated with every message.
            if let Some(rules) = pack::ponytail_prompt(&self.data_dir) {
                let at = prepared_prompt.messages.len() - 1;
                prepared_prompt
                    .messages
                    .insert(at, json!({"role": "system", "content": rules}));
            }
            // Memory as this request sees it: nothing for a console run, while memory is off, or
            // while its file cannot be read (the notice is above). A delegated child reads the
            // rules. It is not part of `prepared_prompt`: its message is set once with the prompt
            // prefix below, and what changes afterwards goes behind the history entry by entry.
            let memory_now = memory_on
                .then(|| self.memory.snapshot(&memory_scope, run.child.is_some()))
                .flatten();
            let prompt_key = PromptKey {
                rules: prepared_prompt.rules.clone(),
                skipped: prepared_prompt.skipped.clone(),
                skills: prepared_prompt.skills.clone(),
                skipped_skills: skipped_skills.clone(),
                file_cap_reached: prepared_prompt.file_cap_reached,
            };
            if !std::mem::replace(&mut rules_noticed, true) {
                let files =
                    folder_notice::first_time(&self.data_dir, &turn.roots, &prepared_prompt.rules);
                if !files.is_empty() {
                    emit(json!({"type":"project_rules_notice","files":files}), None)?;
                }
            }
            if last_prompt.as_ref() != Some(&prompt_key) {
                delivered_rules = prepared_prompt
                    .rules
                    .iter()
                    .chain(prepared_prompt.skipped.iter())
                    .filter_map(|row| row["path"].as_str().map(str::to_owned))
                    .collect();
                rules_truncated = prepared_prompt.file_cap_reached;
                emit(
                    json!({"type":"prompt_context","rules":prepared_prompt.rules,"skipped":prepared_prompt.skipped,"skills":prepared_prompt.skills,"skippedSkills":skipped_skills}),
                    None,
                )?;
                last_prompt = Some(prompt_key);
            }
            let message_id = uuid::Uuid::new_v4().to_string();
            // The provider's prefix cache reads what stays the same from the start of a request, so
            // the prompt set when the context last started over stays in front of the history, and
            // whatever may change goes behind it.
            let current = prepared_prompt
                .messages
                .iter()
                .skip(1)
                .cloned()
                .collect::<Vec<_>>();
            let frozen = {
                // The prefix set when the context last started over: none since the last summary
                // means the next request sets it. With it, what it listed of memory.
                let journal = lock(journal);
                let summarized = journal.last_of("compaction_committed").map(|(at, _)| at);
                journal
                    .last_of("prompt_prefix")
                    .filter(|(at, _)| summarized.is_none_or(|summarized| *at > summarized))
                    .and_then(|(_, record)| {
                        Some((
                            record["event"]["messages"].as_array()?.clone(),
                            record["event"]["memory"].as_array().cloned(),
                        ))
                    })
            };
            // A prefix an older release set has no ledger: its memory message stays as it is and
            // nothing is said about memory behind the history until the next summary.
            let (frozen, memory_ledger) = match frozen {
                Some(frozen) => frozen,
                None => {
                    // The context starts over after a summary: a hook that keeps what the session
                    // knew (Context Mode's) puts it back, as Claude Code's `SessionStart` with
                    // `compact` lets it, before the history of this request is read.
                    let after_summary = lock(journal).last_of("compaction_committed").is_some();
                    if after_summary && run.child.is_none() && hookset.enabled {
                        self.hook_session_start(&hook_context, "compact").await;
                    }
                    let mut messages = current.clone();
                    let mut ledger = vec![];
                    // Memory goes in front of the environment message, the last of the prefix.
                    let built = memory_now
                        .clone()
                        .and_then(|snapshot| memory::prefix::build(&self.memory.with_uses(snapshot)));
                    if let Some(built) = built {
                        let at = messages.len().saturating_sub(1);
                        messages.insert(at, built.message);
                        ledger = built.ledger;
                        // What a new prefix lists of a project's memory reached the model: Settings
                        // does not call it unused.
                        self.memory
                            .store
                            .count_listed(&memory::prefix::listed_keys(&ledger));
                    }
                    emit(
                        json!({"type":"prompt_prefix","messages":messages,"memory":ledger}),
                        None,
                    )?;
                    (messages, Some(ledger))
                }
            };
            // Notes that match what just happened (a failed command, a folder first touched, an entry
            // the user's message names) are written into the conversation once, before this request
            // is built. A delegated child is reminded too: its prefix lists the rules only, and the
            // command it runs may be the one a note is about.
            if let Some(snapshot) = &memory_now {
                let shown = memory_ledger
                    .as_deref()
                    .map(memory::prefix::shown)
                    .unwrap_or_default();
                let named = (!std::mem::replace(&mut memory_message_read, true))
                    .then_some(turn.content.as_str());
                let topic_scores = match &turn_topics {
                    Some(topics) => topics.scores(&self.memory, snapshot, named.is_some()).await,
                    None => HashMap::new(),
                };
                let due = memory::recall::due(
                    &lock(journal).records,
                    snapshot,
                    &touched,
                    &shown,
                    named,
                    &topic_scores,
                );
                // Counted once the record is written, so a failed write is judged again, not
                // counted twice.
                if let Some(event) = due {
                    let delivered = memory::recall::delivered_keys(&event);
                    emit(event, None)?;
                    self.memory.store.count_uses(&delivered);
                }
                // A note delivered for a failed command is judged by the command's next run: the
                // counts rank a note that never helped lower and mark it in Settings.
                let judged = memory::recall::outcomes(&lock(journal).records);
                if let Some(event) = judged {
                    let judged = memory::recall::outcome_keys(&event);
                    emit(event, None)?;
                    self.memory.store.count_outcomes(&judged);
                }
            }
            // The same calls coming back with the same results again and again: one note, written
            // before this request so it stays at its place in every later one.
            let repeated = repeat_guard::due(&lock(journal).records, &run.id);
            if let Some(event) = repeated {
                emit(event, None)?;
            }
            let mut messages = {
                let journal = lock(journal);
                store::messages_for_turn(
                    &journal,
                    profile.public["imageInput"] == true,
                    compaction::context::TurnStyle {
                        replay_reasoning: true,
                        offers_new_chat: run.child.is_none(),
                    },
                )?
            };
            if let Some(text) = self.system_prompt.custom() {
                messages[0]["content"] = json!(text);
            }
            let changed = current
                .iter()
                .filter(|message| !frozen.contains(message))
                .cloned()
                .collect::<Vec<_>>();
            let mut later = vec![prompt::date_message(if folderless {
                &[]
            } else {
                &turn.roots
            })];
            if !changed.is_empty() {
                later.push(prompt::changed_message(&changed));
            }
            // Rules added, changed or removed since the prefix was set, one by one and under a
            // ceiling of their own: one changed entry no longer sends the whole memory again.
            if let Some(ledger) = &memory_ledger {
                if let Some(message) =
                    memory::prefix::delta(ledger, memory_now.as_ref(), &turn.session_id)
                {
                    later.push(message);
                }
            }
            if web_search_on {
                later.push(prompt::web_search_message());
            }
            if let Some(catalogue) = clients.snapshot.code_mode.as_ref().filter(|_| !run.plan_mode()) {
                later.push(mcp::code_mode::system_message(catalogue));
            }
            if computer_use {
                later.push(prompt::computer_use_message(
                    self.mcp.computer_use_handed_over(),
                ));
            }
            later.push(prompt::mode_message(
                if run.plan_mode() {
                    "plan"
                } else if run.bypass() {
                    "bypass"
                } else {
                    "ask_before_edit"
                },
                // Only a sandboxed Windows command can be kept from the network.
                !cfg!(windows)
                    || !command_sandbox
                    || crate::native::sandbox::full_access_network(&self.data_dir),
            ));
            if run.child.is_none() {
                let active = goal::current(lock(journal).of_kinds(goal::KINDS))
                    .filter(goal::Goal::working);
                if let Some(goal) = active {
                    later.push(goal::system_message(&goal));
                }
                if let Some(policy) = self.headless_policy() {
                    later.extend(policy.system_messages());
                }
            }
            let queued = self.tasks.limiter().queued_messages(&turn.session_id).len();
            if let Some(reminder) =
                plan_file::reminder(&lock(journal).of_kinds(plan_file::KINDS), queued)
            {
                later.push(reminder);
            }
            let frozen_count = frozen.len();
            messages.splice(1..1, frozen);
            messages.extend(later);
            if let Some(limit) = trimmed_results {
                compaction::context::trim_tool_results(&mut messages, limit);
            }
            let longest_result = messages
                .iter()
                .filter(|message| message["role"] == "tool")
                .filter_map(|message| message["content"].as_str())
                .map(str::len)
                .max()
                .unwrap_or(0);
            let view_through_seq = processes::deliver_ended(&lock(journal).records, &mut messages);
            // `usage` counts up to the last reply; what the tools returned since then is an estimate.
            let context_bytes = provider::context_bytes(&messages, &clients.snapshot.definitions);
            let context_parts = context_parts::ContextParts::measure(
                &messages,
                frozen_count,
                &clients.snapshot.definitions,
                profile.public["protocol"] != "anthropic_messages",
            );
            let since_usage = last_context_bytes
                .map_or(0, |last: usize| context_bytes.saturating_sub(last) / 4);
            if !threshold_attempted
                && !compacted
                && run.child.is_none()
                && run.group().is_none_or(|group| group.quiet())
                && budget.should_compact(i64::try_from(since_usage).unwrap_or(i64::MAX))
            {
                threshold_attempted = true;
                if !journal_saved(run, journal).await {
                    return Err("Cancelled".into());
                }
                match self
                    .compaction
                    .automatic(self, journal, run.cancel.clone(), profile, "threshold")
                    .await
                {
                    Ok(()) => {
                        compacted = true;
                        threshold_attempted = false;
                        budget.input_tokens = 0;
                        budget.output_tokens = 0;
                        budget.has_usage = false;
                        lock(&self.budgets).insert(
                            turn.session_id.clone(),
                            (budget_key.clone(), budget.clone()),
                        );
                        self.publish_budget(&turn.session_id, &budget);
                        continue;
                    }
                    Err(error) => {
                        emit(
                            json!({"type":"compaction_threshold_failed","message":format!("Proactive context compaction did not complete: {error}")}),
                            None,
                        )?;
                    }
                }
            }
            if let Some((group,child))=&run.child {group.reserve_request(child,provider::context_bytes(&messages,&clients.snapshot.definitions))?;}
            let carries_image = provider::carries_image(&messages);
            let streamed = Arc::new(AtomicBool::new(false));
            let streamed_request = streamed.clone();
            let usage_seen = Arc::new(Mutex::new(Value::Null));
            let usage_seen_request = usage_seen.clone();
            // While the model only works the screen it is asked to think less. A changed effort can cost
            // the provider's cache of the messages, so one look at the screen changes nothing, and the
            // request that plans the work after the first look is thought out as the profile says.
            let low_effort =
                screen_replies >= SCREEN_REPLIES_BEFORE_LOW_EFFORT && self.mcp.computer_use_low_effort();
            let early_tool = if computer_use {
                self.early_tool(run, &clients.snapshot, &hookset)
            } else {
                None
            };
            let toolset_id = clients.snapshot.id.clone();
            let mut early = early_steps::EarlySteps::default();
            // A reply broke off after some of its steps ran: the next request is built again, with them.
            let mut begin_again = false;
            let attempted = loop {
                streamed.store(false, Ordering::SeqCst);
                let started = std::time::Instant::now();
                let mut first_frame = None;
                let mut request_id = Value::Null;
                let (step_sender, step_receiver) = tokio::sync::mpsc::unbounded_channel();
                let mut reader = early_steps::Reader::new(early_tool.as_deref(), step_sender);
                let reply_ended = tokio::sync::Notify::new();
                let request = provider::stream_chat(
                    profile,
                    &turn.session_id,
                    messages.clone(),
                    clients.snapshot.definitions.clone(),
                    provider::chat_max_tokens(profile, limits.max_output),
                    low_effort,
                    Arc::clone(&run.cancel),
                    |mut event, raw| {
                        if computer_use && event["type"] == "provider_frame" && first_frame.is_none() {
                            first_frame = Some(started.elapsed().as_millis());
                        }
                        if event["type"] == "provider_request" {request_id = event["requestId"].clone();event["toolsetId"]=json!(toolset_id);event["viewThroughSeq"]=json!(view_through_seq);}
                        if event["type"] == "usage" {
                            *lock(&usage_seen_request) = event["usage"].clone();
                        }
                        if event["type"] == "text_delta" {
                            streamed_request.store(true, Ordering::SeqCst);
                        }
                        if matches!(event["type"].as_str(), Some("text_delta" | "reasoning_delta")) {
                            event["messageId"] = json!(message_id);
                        }
                        let steps = if event["type"] == "provider_frame" {
                            reader.read(profile, raw.as_ref())
                        } else {
                            Vec::new()
                        };
                        emit(event, raw)?;
                        reader.send(steps);
                        Ok(())
                    },
                );
                // An MCP server that changes meanwhile is closed at the next step; the request is not
                // the server's, so it is not cut off for it.
                let reply = async {
                    let reply = tokio::select!{r=request=>Some(r),_=run.given_way()=>None};
                    reply_ended.notify_one();
                    (reply, started.elapsed())
                };
                let ((reply, model_time), ran) = tokio::join!(
                    reply,
                    Box::pin(self.early_steps(
                        &mut clients,
                        run,
                        journal,
                        &turn.roots,
                        early_tool.as_deref(),
                        step_receiver,
                        &reply_ended,
                    ))
                );
                let ran = match ran {
                    Ok(ran) => ran,
                    Err(error) => {
                        self.settle_interrupted(journal, &run.id)?;
                        return Err(error);
                    }
                };
                let Some(attempted) = reply else {
                    self.settle_early(journal, &run.id, &ran, early_steps::STOPPED)?;
                    return Ok(());
                };
                if computer_use {
                    emit(json!({"type":"computer_use_timing","requestId":request_id,"modelMs":model_time.as_millis(),"firstFrameMs":first_frame,"ok":attempted.is_ok()}),None)?;
                }
                let Err(error) = &attempted else {
                    recovery.completed();
                    early = ran;
                    break attempted;
                };
                let why = if run.cancel.load(Ordering::SeqCst) {
                    early_steps::STOPPED
                } else {
                    early_steps::BROKE_OFF
                };
                self.settle_early(journal, &run.id, &ran, why)?;
                if turn_recovery::goal_waits(journal, run, error) {
                    break attempted;
                }
                match recovery.next(error) {
                    turn_recovery::Next::Refused => break attempted,
                    turn_recovery::Next::Retry(retry) => {
                        recovery
                            .wait(&retry, error, Some(&message_id), "chat", run)
                            .await?;
                        if let Some(group)=run.group(){group.safe()?;}
                        // The same request would get the same reply, cut at the same place: the next
                        // one is built again, with a note that asks for smaller steps.
                        if recovery.cut_again() {
                            cut_note = Some(provider::broken_call(error).map(str::to_owned));
                            break attempted;
                        }
                        // The same request would have the same steps run again.
                        if ran.any() {
                            begin_again = true;
                            break attempted;
                        }
                        if let Some((group,child))=&run.child {
                            group.safe()?;
                            group.reserve_request(child,provider::context_bytes(&messages,&clients.snapshot.definitions))?;
                        }
                    }
                }
            };
            if let Some(call) = cut_note.take() {
                emit(
                    json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":cut_continue_prompt(call.as_deref()),"reason":"cut","attempt":1}),
                    None,
                )?;
                continue;
            }
            if begin_again {
                continue;
            }
            let message = match attempted {
                Ok(message) => message,
                Err(error) => {
                    // Only a provider's own word that the context is full says what the window is: a
                    // number in any other error is not a limit.
                    if provider::context_overflow(&error) {
                        budget.learn_error(&error);
                    }
                    // A summary without a user request only answers the provider's own context-window
                    // refusal. Each one covers more than the last, so this ends when nothing is left to
                    // cover. Text a reply had streamed before the model said so was never in the provider
                    // view, so it does not stand in the way.
                    let eligible = run.child.is_none() && provider::context_overflow(&error);
                    if !eligible {
                        return Err(provider::with_image_hint(error, carries_image));
                    }
                    // A running child writes to this journal, and its result is part of what the
                    // summary has to cover.
                    if let Some(group) = run.group() {
                        let undelivered = group.undelivered();
                        if !undelivered.is_empty() {
                            let results = group.join(&undelivered, true).await?;
                            group.safe()?;
                            group.deliver(results, "automatic")?;
                        }
                    }
                    if !journal_saved(run, journal).await {
                        return Err("Cancelled".into());
                    }
                    let mut compaction = self
                        .compaction
                        .automatic(self, journal, run.cancel.clone(), profile, "automatic")
                        .await;
                    // The summary is a provider request too; an outage must not cost the turn.
                    while let Err(failure) = &compaction {
                        let turn_recovery::Next::Retry(retry) = recovery.next(failure) else {
                            break;
                        };
                        recovery
                            .wait(&retry, failure, None, "compaction", run)
                            .await?;
                        if !journal_saved(run, journal).await {
                            return Err("Cancelled".into());
                        }
                        compaction = self
                            .compaction
                            .automatic(self, journal, run.cancel.clone(), profile, "automatic")
                            .await;
                    }
                    match compaction {
                        Ok(()) => {
                            recovery.completed();
                            compacted = true;
                            threshold_attempted = false;
                            budget.input_tokens = 0;
                            budget.output_tokens = 0;
                            budget.has_usage = false;
                            lock(&self.budgets).insert(
                                turn.session_id.clone(),
                                (budget_key.clone(), budget.clone()),
                            );
                            self.publish_budget(&turn.session_id, &budget);
                            continue;
                        }
                        Err(compaction) => {
                            // Nothing can be summarized and the window is still too small. The tool
                            // results in the journal stay whole; only what this turn sends is cut,
                            // so a turn that can still go on does.
                            cancelled(run)?;
                            let next = compaction::context::TRIM_LADDER
                                .iter()
                                .copied()
                                .find(|limit| {
                                    *limit < longest_result
                                        && trimmed_results.is_none_or(|now| *limit < now)
                                });
                            let Some(limit) = next else {
                                return Err(format!(
                                    "{error} Automatic context compaction did not complete: {compaction}"
                                ));
                            };
                            trimmed_results = Some(limit);
                            emit(
                                json!({"type":"context_trimmed","maxToolResultBytes":limit,"reason":compaction}),
                                None,
                            )?;
                            continue;
                        }
                    }
                }
            };
            // A reply came through the summary, so the context can fill up and be summarized again. Only
            // a request the summary did not make small enough ends the turn.
            compacted = false;
            let usage = lock(&usage_seen).clone();
            last_context_bytes = Some(context_bytes);
            if let Some(prompt) = usage["prompt_tokens"].as_i64() {
                budget.input_tokens = prompt.max(0);
                budget.output_tokens = usage["completion_tokens"].as_i64().unwrap_or(0).max(0);
                budget.has_usage = true;
                budget.cached_prompt_tokens =
                    provider::cached_prompt_tokens(&usage).map(|cached| cached as i64);
                let view = budget.view();
                // Measured the way `should_compact` measures, so the runway ends where the summary starts.
                // Only what came after the last summary counts, read from the newest back.
                let turns_left = {
                    let journal = lock(journal);
                    let summarized = journal
                        .last_of("compaction_committed")
                        .and_then(|(_, record)| record["seq"].as_u64());
                    let left = context_parts::runway(
                        journal
                            .of_kind("usage")
                            .rev()
                            .take_while(|record| record["seq"].as_u64() > summarized),
                        Some(run.id.as_str()),
                        budget.input_tokens + budget.output_tokens,
                        view.compact_at,
                    );
                    left
                };
                self.sessions.broadcast_to_session(
                    &turn.session_id,
                    MessageType::CONTEXT_BUDGET,
                    context_parts::budget_payload(
                        view.to_payload(),
                        Some(&context_parts),
                        turns_left,
                    ),
                    None,
                );
                lock(&self.budgets).insert(
                    turn.session_id.clone(),
                    (budget_key.clone(), budget.clone()),
                );
            }
            let truncated = message["__nativeTruncated"] == true;
            let filtered = message["__nativeFiltered"] == true;
            let mut message = message;
            if let Some(object) = message.as_object_mut() {
                object.remove("__nativeTruncated");
                object.remove("__nativeFiltered");
            }
            // Some models number their calls from the start of every reply. The journal and the next
            // request need each ID once, so a repeat gets a new one; `provider.raw` keeps what was sent.
            if let Some(calls) = message
                .get_mut("tool_calls")
                .and_then(Value::as_array_mut)
            {
                for call in calls {
                    if call["id"].as_str().is_some_and(|id| seen.contains(id)) {
                        call["id"] = json!(format!("call_{}", uuid::Uuid::new_v4()));
                    }
                }
            }
            // A reply that came out without the call its steps belong to, as one the provider's filter
            // stopped: they get a call of their own.
            if early.any() && message["tool_calls"][0]["function"]["name"] != early.tool.as_str() {
                self.settle_early(journal, &run.id, &early, early_steps::BROKE_OFF)?;
                early = early_steps::EarlySteps::default();
            }
            let mut shown = json!({"type":"assistant_message","messageId":message_id,"text":message["content"]});
            if let Some(reasoning) = message.get("reasoning_content") {
                shown["reasoning"] = reasoning.clone();
            }
            emit(shown, None)?;
            emit(json!({"type":"provider_message","message":message}), None)?;
            if std::mem::take(&mut title_pending) {
                self.request_title(turn, profile, &message);
            }
            // The provider's own filter stopped the reply. What it had said stays, and the model is asked
            // to go on another way; a request the filter keeps stopping ends the turn, not the chat.
            if filtered {
                if early.any() {
                    let id = message["tool_calls"][0]["id"].as_str().unwrap_or("filtered");
                    self.early_result(journal, &run.id, id, &early, early_steps::BROKE_OFF)?;
                }
                let attempt = recovery.filtered_attempt();
                if attempt > MAX_FILTERED_RETRIES {
                    return Err("Provider's content filter stopped this reply several times in a row. Rephrase the request to continue.".into());
                }
                emit(
                    json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":FILTER_CONTINUE_PROMPT,"reason":"filter","attempt":attempt}),
                    None,
                )?;
                continue;
            }
            recovery.filter_passed();
            if truncated {
                if let Some(calls) = message["tool_calls"].as_array().filter(|c| !c.is_empty()) {
                    for call in calls {
                        let id = call["id"].as_str().unwrap_or("truncated");
                        let name = call["function"]["name"].as_str().unwrap_or("unknown");
                        seen.insert(id.to_owned());
                        if early.any() {
                            let early = std::mem::take(&mut early);
                            self.early_result(journal, &run.id, id, &early, early_steps::CUT_OFF)?;
                            continue;
                        }
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":"The provider response was cut off by its output limit. This call was not executed; retry it with smaller arguments or split the change."},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                    }
                    if run.cancel.load(Ordering::SeqCst){return Err("Cancelled".into());}
                    continue;
                }
                // Asked to go on in smaller steps, as on the CLI.
                let attempt = recovery.output_attempt();
                emit(
                    json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":OUTPUT_CONTINUE_PROMPT,"reason":"output","attempt":attempt}),
                    None,
                )?;
                continue;
            }
            recovery.output_completed();
            let Some(calls) = message["tool_calls"].as_array().filter(|c| !c.is_empty()) else {
                if let Some(group)=run.group(){
                    let undelivered=group.undelivered();
                    if !undelivered.is_empty(){
                        let results=group.join(&undelivered,true).await?;
                        group.safe()?;
                        group.deliver(results,"automatic")?;
                        continue;
                    }
                }
                // The child answered while the user's message waited: it gets one more step with it, so
                // the message is not lost because the model happened to stop. With no request left the
                // text goes back to the user when the task ends. The messages are recorded here, so a
                // withdrawal in between cannot leave a request that ends on the model's own answer.
                if let Some((group, child)) = &run.child {
                    if child.has_waiting_steers()
                        && group.requests_left(child)
                        && group.record_steers(child, &|event| emit(event, None))? > 0
                    {
                        continue;
                    }
                }
                // A child's report names its four sections. One that lacks some is sent back, at
                // most twice and only while the child has requests left, and is then taken as it is.
                if let Some((group, child)) = &run.child {
                    let missing = delegation::report::missing(&delegation::report::text_of(&message));
                    if !missing.is_empty()
                        && report_reminders < delegation::report::MAX_REMINDERS
                        && group.requests_left(child)
                        && self.reminds_reports()
                    {
                        report_reminders += 1;
                        emit(
                            json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":delegation::report::reminder(&missing),"reason":"report","attempt":report_reminders,"maxAttempts":delegation::report::MAX_REMINDERS}),
                            None,
                        )?;
                        continue;
                    }
                }
                // A tool call written as text ran nothing. The model is told so and asked again, at
                // most twice a turn and, for a child, only while it has requests left.
                let reply_text = delegation::report::text_of(&message);
                if tool_text_nudges < early_stop::MAX_TOOL_TEXT_NUDGES
                    && run
                        .child
                        .as_ref()
                        .is_none_or(|(group, child)| group.requests_left(child))
                {
                    let offered = |name: &str| {
                        clients
                            .snapshot
                            .definitions
                            .iter()
                            .any(|definition| definition["function"]["name"] == name)
                    };
                    // A Jira or Bitbucket tool behind atlassian_run is a tool of this request too.
                    let is_tool = |name: &str| {
                        offered(name)
                            || tool_groups::holding(&clients.snapshot, name).is_some()
                            || (offered(crate::atlassian::agent_tools::RUN)
                                && clients
                                    .snapshot
                                    .hidden
                                    .iter()
                                    .any(|definition| definition["function"]["name"] == name))
                    };
                    if let Some(what) = early_stop::tool_call_text(&reply_text, &is_tool) {
                        tool_text_nudges += 1;
                        emit(
                            json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":early_stop::tool_text_note(&what),"reason":"tool_text","attempt":tool_text_nudges,"maxAttempts":early_stop::MAX_TOOL_TEXT_NUDGES}),
                            None,
                        )?;
                        continue;
                    }
                }
                // A turn that stops with open steps of its own plan is shown them once, unless it
                // ends by asking the user; never in plan mode and never for a delegated task.
                if run.child.is_none()
                    && !plan_nudged
                    && !run.plan_mode()
                    && !early_stop::asks_the_user(&reply_text)
                {
                    let open = early_stop::open_steps(lock(journal).records.iter(), &run.id);
                    if !open.is_empty() {
                        plan_nudged = true;
                        emit(
                            json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":early_stop::open_plan_note(&open),"reason":"open_plan","attempt":1,"maxAttempts":1}),
                            None,
                        )?;
                        continue;
                    }
                }
                // A turn that changed files and ran no command after its last change is asked once
                // to check it, in a chat with a project and outside plan mode; never for a
                // delegated task, whose report says how it was verified.
                if run.child.is_none()
                    && !verify_nudged
                    && !folderless
                    && self.nudges_verification()
                    && !run.plan_mode()
                    && !early_stop::asks_the_user(&reply_text)
                {
                    let unverified =
                        early_stop::unverified_writes(lock(journal).records.iter(), &run.id);
                    if !unverified.is_empty() {
                        verify_nudged = true;
                        emit(
                            json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":early_stop::verify_note(&unverified),"reason":"verify","attempt":1,"maxAttempts":1}),
                            None,
                        )?;
                        continue;
                    }
                }
                // `Stop` runs when a root turn is about to end and `SubagentStop` when a delegated
                // task's turn is. A block is one more step until eight have been spent in this turn.
                {
                    let event = if run.child.is_none() {
                        "Stop"
                    } else {
                        "SubagentStop"
                    };
                    let blocked = self
                        .hook_stop(&hook_context, event, stop_blocks > 0)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = blocked {
                        // The hook always runs: a ninth block is what ends the turn, not the
                        // counter reaching eight.
                        if stop_blocks >= hooks::apply::MAX_STOP_BLOCKS {
                            emit(
                                json!({"type":"hook_notice","message":format!("A {event} hook asked the agent to continue after 8 {event} blocks in this turn; the turn ended.")}),
                                None,
                            )?;
                            return Ok(());
                        }
                        stop_blocks += 1;
                        self.emit_hook_context(&hook_context, event, &reason)?;
                        continue;
                    }
                }
                // What the turn's commands taught becomes notes of the folder they ran in: a
                // command that failed and what then worked. No request is made for it here.
                if run.child.is_none() && memory_on {
                    let signals = {
                        let journal = lock(journal);
                        memory::capture::signals(
                            journal
                                .records
                                .iter()
                                .filter(|record| record["runId"] == json!(run.id)),
                        )
                    };
                    if !signals.is_empty() {
                        if let Some(event) =
                            self.capture_notes(signals, turn, &memory_scope, profile)
                        {
                            emit(event, None)?;
                        }
                    }
                    // A correction in words or a struggle: one side request may say what the turn
                    // taught. It runs after the turn, so the chat is idle while it is asked.
                    let curating = code_search.as_ref().map(|search| memory::Curating {
                        embedder: Arc::clone(&search.embedder),
                        vector: turn_topics.as_ref().and_then(memory::TurnTopics::vector),
                        source: turn_topics.as_ref().map_or_else(
                            || search.embedder.notes_source(),
                            |topics| topics.source().to_owned(),
                        ),
                    });
                    self.curate_turn(journal, &run.id, turn, &memory_scope, profile, curating);
                }
                // What the user may send next, greyed out in the composer until they take it.
                self.request_prompt_suggestion(run, journal, turn, profile, &message);
                // Left alone long enough, a large chat is summarized before its cache runs out.
                self.arm_idle_compaction(run, journal, turn);
                return Ok(());
            };
            // The calls run one after another, in the order the model sent them. Only a run of
            // read-only calls is read together, when the loop reaches its first one (`read_batch`).
            let mut read_ahead = read_batch::ReadBatch::default();
            screen_replies = if calls.iter().all(|call| {
                call["function"]["name"]
                    .as_str()
                    .and_then(|name| clients.snapshot.routes.get(name))
                    .is_some_and(|route| mcp::computer_use::owned(&route.server))
            }) {
                screen_replies.saturating_add(1)
            } else {
                0
            };
            for (call_index, call) in calls.iter().enumerate() {
                let id = call["id"].as_str().unwrap();
                let name = call["function"]["name"].as_str().unwrap();
                seen.insert(id.to_owned());
                let raw_args = call["function"]["arguments"].as_str().unwrap_or("");
                // Only the reply's first call can have had steps run while it was written.
                let early = std::mem::take(&mut early);
                if early.any() {
                    let whole = serde_json::from_str::<Value>(raw_args).is_ok_and(|args| {
                        early.fits(&args)
                            && clients
                                .snapshot
                                .routes
                                .get(name)
                                .is_some_and(|route| route.validator.is_valid(&args))
                    });
                    let stopped = run.cancel.load(Ordering::SeqCst);
                    if stopped || early.lost.is_some() || !whole {
                        let why = if stopped {
                            early_steps::STOPPED
                        } else if early.lost.is_some() {
                            early_steps::UNANSWERED
                        } else {
                            early_steps::UNREADABLE
                        };
                        if let Ok(args) = serde_json::from_str::<Value>(raw_args) {
                            emit(
                                json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                                None,
                            )?;
                        }
                        self.early_result(journal, &run.id, id, &early, why)?;
                        cancelled(run)?;
                        // As after any call whose outcome is unknown, the reply's other calls do not
                        // run: they were decided before.
                        if early.lost.is_some() {
                            break;
                        }
                        continue;
                    }
                }
                let args: Value = match serde_json::from_str(raw_args) {
                    Ok(args) => args,
                    Err(_) => {
                        let preview = raw_args.chars().take(200).collect::<String>();
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":format!("Tool arguments were not valid JSON: {preview}. Resend this call with complete JSON arguments.")},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                };
                // Arguments are one JSON object. `null`, a list, a number or plain text is the model's
                // mistake and goes back to it as one; every tool and card below reads fields of an
                // object. An object sent as a JSON string is only spelled wrong and is read as one.
                let args = match args {
                    Value::String(text) => serde_json::from_str::<Value>(&text)
                        .ok()
                        .filter(Value::is_object)
                        .unwrap_or(Value::String(text)),
                    other => other,
                };
                if !args.is_object() {
                    let kind = match &args {
                        Value::Null => "null",
                        Value::Array(_) => "a list",
                        Value::String(_) => "text",
                        Value::Number(_) => "a number",
                        _ => "a boolean",
                    };
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":format!("Tool arguments must be a JSON object, not {kind}. Resend this call with its arguments as an object, {{}} when it takes none.")},"isError":true,"outcome":"not_started"}),
                        None,
                    )?;
                    continue;
                }
                // A held-back tool called by its name loads its group first: the call runs, and the
                // next request offers the whole group (`tool_groups`).
                if let Some(group) = tool_groups::holding(&clients.snapshot, name) {
                    tool_groups::load(&mut clients.snapshot, &[group]);
                    emit(clients.snapshot.event(), None)?;
                }
                // A Jira or Bitbucket tool called by its own name, as older chats did, runs while
                // the chat has `atlassian_run` to reach it.
                let offered = |wanted: &str| {
                    clients
                        .snapshot
                        .definitions
                        .iter()
                        .any(|d| d["function"]["name"] == wanted)
                };
                let hidden = clients
                    .snapshot
                    .hidden
                    .iter()
                    .any(|d| d["function"]["name"] == name)
                    && offered(crate::atlassian::agent_tools::RUN);
                if !offered(name) && !hidden {
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":format!("Tool '{name}' is not available in this request snapshot. Use one of the provided tools.")},"isError":true,"outcome":"not_started"}),
                        None,
                    )?;
                    continue;
                }
                // The opening snapshot has to hold the folders as they were before this call.
                if checkpoints::workspace::changes_files(name) {
                    run.opening.taken(&run.cancel).await?;
                }
                if name == "ask_user" {
                    self.ask_user_call(run, journal, &hook_context, id, &args)
                        .await?;
                    cancelled(run)?;
                    continue;
                }
                if name == "offer_new_chat" {
                    let offer = new_chat::Offer {
                        turn,
                        id,
                        args: &args,
                        alone: calls.len() == 1,
                    };
                    let moved = self
                        .offer_new_chat_call(run, journal, &hook_context, offer)
                        .await?;
                    cancelled(run)?;
                    // The message is the new chat's now: this turn asks nothing more of the model.
                    if moved {
                        return Ok(());
                    }
                    continue;
                }
                if name == "request_secret" {
                    self.request_secret_call(run, journal, &hook_context, id, &args)
                        .await?;
                    cancelled(run)?;
                    continue;
                }
                if name == "report_progress" {
                    let Some((group, child)) = &run.child else {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":"report_progress is for delegated tasks"},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    };
                    group.reserve_tool(child)?;
                    match delegation::report::progress(&args) {
                        Ok((doing, why)) => {
                            let verdict = self
                                .hook_pre_tool(&hook_context, name, &args, id)
                                .await;
                            cancelled(run)?;
                            if let Some(reason) = hooks::apply::refusal(verdict, false) {
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                continue;
                            }
                            emit(
                                json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                                None,
                            )?;
                            group.report_progress(child, &doing, why.as_deref())?;
                            let response = json!({"status":"ok"});
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":response,"isError":false}),
                                None,
                            )?;
                            self.hook_post_tool(&hook_context, name, &args, id, &response)
                                .await;
                            cancelled(run)?;
                        }
                        Err(error) => {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                        }
                    }
                    continue;
                }
                if name == "update_plan" {
                    if let Some((group, child)) = &run.child {
                        group.reserve_tool(child)?;
                    }
                    let args = tools::repair_arguments(name, &args);
                    match plan_steps(&args) {
                        Ok(steps) => {
                            let verdict = self
                                .hook_pre_tool(&hook_context, name, &args, id)
                                .await;
                            cancelled(run)?;
                            if let Some(reason) = hooks::apply::refusal(verdict, false) {
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                continue;
                            }
                            emit(
                                json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                                None,
                            )?;
                            emit(json!({"type":"plan_updated","steps":steps}), None)?;
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"status":"ok","steps":steps},"isError":false}),
                                None,
                            )?;
                            let response = json!({"status":"ok","steps":steps});
                            self.hook_post_tool(&hook_context, name, &args, id, &response)
                                .await;
                            cancelled(run)?;
                        }
                        Err(error) => {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                        }
                    }
                    continue;
                }
                if name == tool_groups::LOAD {
                    let groups = match tool_groups::requested(&args) {
                        Ok(groups) => groups,
                        Err(error) => {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            continue;
                        }
                    };
                    let verdict = self.hook_pre_tool(&hook_context, name, &args, id).await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let mut loading = tool_groups::load(&mut clients.snapshot, &groups);
                    let mut changed = loading.changed();
                    if loading.screen {
                        match self
                            .mcp
                            .connect_computer_use(
                                &mut clients,
                                &turn.roots,
                                text_only,
                                run.cancel.clone(),
                                &mut |event| emit(event, None),
                            )
                            .await
                        {
                            Ok(()) => {
                                computer_use = true;
                                // A console run's `--disallowed-tools` holds for the screen too.
                                if let Some(policy) = self.headless_policy() {
                                    policy.narrow(&mut clients.snapshot);
                                }
                                tool_groups::screen_connected(&mut clients.snapshot, &mut loading);
                                changed = true;
                            }
                            Err(error) => {
                                if run.cancel.load(Ordering::SeqCst) {
                                    return Err(error);
                                }
                                loading.fail(tool_groups::SCREEN, error);
                            }
                        }
                    }
                    if changed {
                        emit(clients.snapshot.event(), None)?;
                    }
                    let (response, failed) = loading.response(&clients.snapshot);
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":response,"isError":failed}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &response)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                // `atlassian_tools` reads the turn's catalogue and asks no server.
                if name == crate::atlassian::agent_tools::SEARCH {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let (content, is_error) =
                        match crate::atlassian::agent_tools::search(&clients.snapshot.hidden, &args) {
                            Ok(found) => (found, false),
                            Err(error) => (json!({"error":error}), true),
                        };
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                // `atlassian_run` is the tool it names from here on: its hook, its card, its grant
                // and its records, as when the tool was called by its own name.
                let routed = if name == crate::atlassian::agent_tools::RUN {
                    match crate::atlassian::agent_tools::unwrap_run(&clients.snapshot.hidden, &args) {
                        Ok(routed) => Some(routed),
                        Err(error) => {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            continue;
                        }
                    }
                } else {
                    None
                };
                let (name, args) = match &routed {
                    Some((tool, arguments)) => (tool.as_str(), arguments.clone()),
                    None => (name, args),
                };
                if crate::atlassian::agent_tools::is_tool(name) {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let session = lock(journal).session_id.clone();
                    // A change of Jira or Bitbucket is the user's to approve, in every mode: it
                    // reaches the company's servers and the app cannot undo it.
                    if crate::atlassian::agent_tools::is_change(name) {
                        let preview = match self.atlassian.get() {
                            _ if run.plan_mode() => {
                                Err("Plan mode permits read-only tools only".to_owned())
                            }
                            Some((atlassian, _)) if run.child.is_none() => {
                                crate::atlassian::agent_tools::change_preview(atlassian, name, &args)
                            }
                            _ => Err("Jira and Bitbucket are not available to this chat.".to_owned()),
                        };
                        let preview = match preview {
                            Ok(preview) => preview,
                            Err(error) => {
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                continue;
                            }
                        };
                        let every_time = crate::atlassian::agent_tools::asks_every_time(name, &args);
                        let grant = GrantKind::Atlassian(name);
                        let request = uuid::Uuid::new_v4().to_string();
                        let (approved, reason) = if !every_time
                            && self.granted(&turn.session_id, &grant, &turn.roots)
                        {
                            emit(
                                json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":name,"preview":preview,"scope":"session"}),
                                None,
                            )?;
                            (true, None)
                        } else {
                            let (tx, rx) = oneshot::channel();
                            *lock(&run.pending) = Some(Pending {
                                request: request.clone(),
                                call: id.into(),
                                sender: tx,
                                command: None,
                                secret: false,
                                saved: None,
                            });
                            emit(
                                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":name,"arguments":args,"preview":preview}),
                                None,
                            )?;
                            let decision = tokio::select! {_ = provider::cancelled(&run.cancel)=>None,decision=rx=>decision.ok()};
                            lock(&run.pending).take();
                            let approved = decision.as_ref().is_some_and(|answer| answer.approved);
                            if approved
                                && !every_time
                                && decision.as_ref().is_some_and(|answer| answer.session)
                            {
                                self.remember(&turn.session_id, &grant, &turn.roots);
                            }
                            emit(
                                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved,"network":false,"cancelled":run.cancel.load(Ordering::SeqCst)}),
                                None,
                            )?;
                            (approved, decision.and_then(|answer| answer.reason))
                        };
                        cancelled(run)?;
                        if !approved {
                            let error = match reason.filter(|reason| !reason.trim().is_empty()) {
                                Some(reason) => format!("The user declined this tool action and said: {reason}"),
                                None => "The user declined this tool action.".into(),
                            };
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            continue;
                        }
                        // The chat moved to plan mode while the card was open.
                        if let Some(content) = stale_approval(true, &[]).filter(|_| run.plan_mode()) {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":content,"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            continue;
                        }
                    }
                    let outcome = match self.atlassian.get() {
                        // Offered to a root chat only; this holds if a child's model calls it anyway.
                        Some((atlassian, work)) if run.child.is_none() => {
                            crate::atlassian::agent_tools::run(atlassian, work, name, &args, &session).await
                        }
                        _ => Err("Jira and Bitbucket are not available to this chat.".to_owned()),
                    };
                    cancelled(run)?;
                    let (content, is_error) = match outcome {
                        Ok(value) => (value, false),
                        Err(error) => (json!({"error":error}), true),
                    };
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                // The project's earlier chats: read only, so plan mode has it too. Its result is not
                // the project's own text, so memory counts it as outside content.
                if name == chat_search::NAME && run.child.is_none() {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let (content, is_error) = match chat_search::run(
                        &self.store,
                        &self.data_dir,
                        code_search.as_ref().map(|search| &*search.embedder),
                        &turn.working_dir,
                        &turn.session_id,
                        &args,
                    )
                    .await
                    {
                        Ok(value) => (value, false),
                        Err(error) => (json!({"error":error}), true),
                    };
                    cancelled(run)?;
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                if matches!(name, "write_plan" | "read_plan") {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let dir = lock(journal).dir.clone();
                    let content = if name == "write_plan" {
                        plan_file::write(&dir, &args)
                    } else {
                        plan_file::read(&dir, &args).map(|text| json!({"content":text}))
                    };
                    let (content, is_error) = match content {
                        Ok(value) => (value, false),
                        Err(error) => (json!({"error":error}), true),
                    };
                    if name == "write_plan" && !is_error {
                        emit(
                            json!({"type":"plan_saved","bytes":content["bytes"],"sha256":content["sha256"]}),
                            None,
                        )?;
                    }
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                // The canvas and the notes: files of the chat and of the user, never the project's, so
                // there is nothing to approve. A change to the canvas is a record the tab follows.
                if run.child.is_none()
                    && (canvas::is_tool(name) || crate::notes::tools::is_tool(name))
                {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let outcome = if canvas::is_tool(name) {
                        let dir = lock(journal).dir.clone();
                        canvas::run(&dir, name, &args).map(|outcome| (outcome.result, outcome.event))
                    } else {
                        crate::notes::tools::run(
                            &crate::notes::Notes::at(&self.data_dir),
                            &turn.working_dir,
                            &turn.session_id,
                            name,
                            &args,
                        )
                        .map(|result| (result, None))
                    };
                    let (content, is_error) = match outcome {
                        Ok((value, event)) => {
                            if let Some(event) = event {
                                emit(event, None)?;
                            }
                            if name == crate::notes::tools::ADD {
                                let mut payload = serde_json::Map::new();
                                payload.insert("workingDir".into(), json!(turn.working_dir));
                                self.sessions
                                    .broadcast_to_all(MessageType::NOTES_CHANGED, payload);
                            }
                            (value, false)
                        }
                        Err(error) => (json!({"error":error}), true),
                    };
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                if matches!(
                    name,
                    "list_processes" | "read_process_output" | "stop_process"
                ) {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    emit(
                        json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                        None,
                    )?;
                    let content = match self
                        .process_tool(turn, journal, &run.id, name, &args)
                        .await
                    {
                        Ok(value) => value,
                        Err(error) => json!({"error":error}),
                    };
                    let is_error = content.get("error").is_some();
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                if let Some((group,child))=&run.child{group.reserve_tool(child)?;}
                if let Some((_,child))=&run.child {
                    if !child.on_prepared_worktree(&self.worktrees,&turn.roots[0])? {
                        return Err("Child worktree identity changed before tool preparation".into());
                    }
                }
                emit(
                    json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                    None,
                )?;
                // What earlier calls read is in the journal by now; only its new records are read.
                // Before the context, whose own `lock(journal)` lasts to the end of its statement.
                {
                    let journal = lock(journal);
                    lock(&run.read_files).update(&journal.records);
                }
                let mut context = ToolContext {
                    roots: {
                        let mut roots = turn.roots.clone();
                        if let Some(tree) = lock(&run.merge_root).clone().filter(|tree| !roots.contains(tree)) {
                            roots.push(tree);
                        }
                        roots
                    },
                    isolated_worktree: run.child.is_some(),
                    session_id: turn.session_id.clone(),
                    run_id: run.id.clone(),
                    tool_call_id: id.into(),
                    plan_mode: run.plan_mode(),
                    cancelled: Arc::clone(&run.cancel),
                    output_dir: lock(journal).dir.join("output"),
                    credential_env: profile.public["environmentVariable"]
                        .as_str()
                        .filter(|_| profile.public["credentialSource"] == "environment")
                        .map(str::to_owned),
                    command_env: profile.public["commandEnv"]
                        .as_array()
                        .map(|names| names.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .unwrap_or_default(),
                    toolchain_home: self.toolchain_home.clone(),
                    skills_dir: self.skills.folder(),
                    data_dir: Some(self.data_dir.clone()),
                    touched_dirs: Arc::clone(&run.touched_dirs),
                    read_files: Some(Arc::clone(&run.read_files)),
                    checkpoint: None,
                    processes: Some(Arc::clone(&self.processes)),
                    web_search: self.web_search.search(),
                    code_search: code_search.clone(),
                    journal_emitter: {
                        let runtime = Arc::clone(self);
                        let journal = Arc::clone(journal);
                        let run_id = run.id.clone();
                        Some(Arc::new(move |event: Value| {
                            runtime.emit(&journal, &run_id, event, None)
                        })
                            as crate::native::tools::JournalEmitter)
                    },
                    on_process_change: {
                        let runtime = Arc::clone(self);
                        let session = turn.session_id.clone();
                        Some(Arc::new(move || runtime.push_processes(&session))
                            as crate::native::tools::ChangeNotifier)
                    },
                    force_card: false,
                    formatter: self.formatter.for_edit(),
                    command_sandbox: crate::native::sandbox::enabled(&self.data_dir),
                };
                if name == task_plan::TOOL {
                    // The tasks of an approved plan join the run's group, as delegate_task's do.
                    let plan_group = || {
                        lock(&run.group)
                            .get_or_insert_with(|| {
                                let group = delegation::Group::new(self, turn, run, journal.clone(), profile.clone(), clients.snapshot.generation.clone());
                                lock(&self.groups).insert((lock(journal).dir.clone(), run.id.clone()), group.clone());
                                group
                            })
                            .clone()
                    };
                    self.task_plan_call(run, journal, &hook_context, context.plan_mode, plan_group, id, &args)
                        .await?;
                    cancelled(run)?;
                    continue;
                }
                if name == merge::TOOL {
                    // The lead's own: a child has no tasks to merge. It writes only the new merge
                    // worktree, so it shows no card, but plan mode keeps it out like any write.
                    let validation = if run.child.is_some() {
                        Err("Children cannot merge task results".to_string())
                    } else if context.plan_mode {
                        Err("Plan mode permits read-only tools only".to_string())
                    } else {
                        merge::parse(&args).map(|_| ())
                    };
                    if let Err(error) = validation {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    let content = match self
                        .merge_task_results(turn, run, id, &context.roots, &args)
                        .await
                    {
                        Ok(value) => value,
                        Err(error) => json!({"error":error}),
                    };
                    let is_error = content.get("error").is_some();
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                if matches!(name,"delegate_task"|"follow_up_task"|"wait_for_tasks"|"cancel_task") {
                    if run.child.is_some(){return Err("Children cannot delegate".into());}
                    let existing=run.group();
                    let validation=match name {
                        "delegate_task"=>delegation::validate_launch(&args),
                        "follow_up_task"=>delegation::validate_follow_up(&args),
                        "wait_for_tasks"=>delegation::parse_wait(&args).map(|_|()),
                        _=>delegation::parse_cancel(&args).map(|_|())
                    }.and_then(|_|if !matches!(name,"delegate_task"|"follow_up_task")&&existing.is_none(){Err("No accepted native task group exists in this root run".into())}else{Ok(())});
                    if let Err(error)=validation {emit(json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true}),None)?;continue;}
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = hooks::apply::refusal(verdict, false) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    let group={
                        let mut owned=lock(&run.group);
                        owned.get_or_insert_with(||{
                            let group=delegation::Group::new(self,turn,run,journal.clone(),profile.clone(),clients.snapshot.generation.clone());
                            lock(&self.groups).insert((lock(journal).dir.clone(),run.id.clone()),group.clone());group
                        }).clone()
                    };
                    // A child's seed and the receipts are read from the journal file.
                    if matches!(name,"delegate_task"|"follow_up_task") && !journal_saved(run, journal).await {
                        return Err("Cancelled".into());
                    }
                    let control=async {
                        match name {
                            "delegate_task"=>group.launch(&args,id),
                            "follow_up_task"=>group.follow_up(&args,id),
                            "wait_for_tasks"=>{let ids=delegation::parse_wait(&args)?;Ok(json!(group.join(&ids,true).await?))},
                            _=>{let task=delegation::parse_cancel(&args)?;group.cancel(&task)?;Ok(json!(group.join(&[task],true).await?))}
                        }
                    }.await;
                    if control.is_err()&&group.ids().is_empty(){
                        let mut owned=lock(&run.group);
                        if owned.as_ref().is_some_and(|current|Arc::ptr_eq(current,&group)){
                            owned.take();lock(&self.groups).remove(&(lock(journal).dir.clone(),run.id.clone()));
                        }
                    }
                    #[cfg(test)]
                    if self.panic_after_delegation.swap(false,Ordering::SeqCst){panic!("native delegation test panic");}
                    let (value,is_error)=match control{Ok(value)=>(value,false),Err(error)=>(json!({"error":error}),true)};
                    emit(json!({"type":"tool_result","toolCallId":id,"name":name,"content":value.clone(),"isError":is_error}),None)?;
                    self.hook_post_tool(&hook_context, name, &args, id, &value).await;
                    cancelled(run)?;
                    if !matches!(name,"delegate_task"|"follow_up_task")&&!is_error{group.deliver(value.as_array().unwrap().clone(),"tool")?;}
                    continue;
                }
                if mcp::code_mode::is_surface(name) {
                    if let Err(error) = self
                        .code_mode_call(&mut clients, run, journal, &hook_context, &mut context, name, &args)
                        .await
                    {
                        if !mcp::unknown_outcome(&error) {
                            return Err(error);
                        }
                        break;
                    }
                    cancelled(run)?;
                    continue;
                }
                if name == "list_mcp_resources" {
                    let valid = args.as_object().is_some_and(|object| object.is_empty());
                    if valid {
                        let verdict = self
                            .hook_pre_tool(&hook_context, name, &args, id)
                            .await;
                        cancelled(run)?;
                        if let Some(reason) = hooks::apply::refusal(verdict, false) {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            continue;
                        }
                    }
                    let content = if !valid {
                        json!({"error":"list_mcp_resources takes no arguments"})
                    } else {
                        let resources = clients
                            .snapshot
                            .resources
                            .iter()
                            .map(ResourceRoute::public)
                            .collect::<Vec<_>>();
                        let catalogue = json!({"resources": resources});
                        match tools::result_text(&context, &catalogue.to_string()) {
                            Ok(value) => value,
                            Err(error) => json!({"error":error}),
                        }
                    };
                    let is_error = content.get("error").is_some();
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                        None,
                    )?;
                    self.hook_post_tool(&hook_context, name, &args, id, &content)
                        .await;
                    cancelled(run)?;
                    continue;
                }
                if name == "read_mcp_resource" {
                    let verdict = self
                        .hook_pre_tool(&hook_context, name, &args, id)
                        .await;
                    cancelled(run)?;
                    context.force_card = matches!(verdict, hooks::apply::PreVerdict::Ask);
                    if let Some(reason) = hooks::apply::refusal(verdict, true) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    if let Err(error) = self
                        .mcp_resource_call(&mut clients, run, journal, &context, &args)
                        .await
                    {
                        if run.child.is_some() || run.group().is_some() || !mcp::unknown_outcome(&error) {
                            return Err(error);
                        }
                        break;
                    }
                    self.hook_after_mcp(&hook_context, name, &args, id).await;
                    continue;
                }
                if clients.snapshot.routes.contains_key(name) {
                    let hook_name = clients.snapshot.hook_name(name);
                    let verdict = self
                        .hook_pre_tool(&hook_context, &hook_name, &args, id)
                        .await;
                    cancelled(run)?;
                    context.force_card = matches!(verdict, hooks::apply::PreVerdict::Ask);
                    if let Some(reason) = hooks::apply::refusal(verdict, true) {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                    if let Err(error) = self.mcp_call_after(&mut clients,run,journal,&context,name,&args,&early).await {
                        // The outcome is on record and the model is told not to assume it, so only a
                        // run other work depends on has to stop. This reply's other calls do not run:
                        // they were decided before this one's outcome was unknown.
                        if run.child.is_some() || run.group().is_some() || !mcp::unknown_outcome(&error) {
                            return Err(error);
                        }
                        break;
                    }
                    self.hook_after_mcp(&hook_context, &hook_name, &args, id).await;
                    continue;
                }
                let mut effect_lease=None;
                // `PreToolUse` runs after the arguments are known and BEFORE `prepare`, because a
                // read-only tool produces its whole result inside it.
                match self
                    .hook_pre_tool(&hook_context, name, &args, id)
                    .await
                {
                    hooks::apply::PreVerdict::Pass => {}
                    hooks::apply::PreVerdict::Ask => context.force_card = true,
                    hooks::apply::PreVerdict::Deny(reason) => {
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":reason},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        continue;
                    }
                }
                // A stopped turn must not go on to prepare or run the action: the guard that would
                // have stopped it was killed with the hook.
                cancelled(run)?;
                let prepared = if name == "apply_task_result" {
                    match delegation::parse_apply(&args) {
                        Err(error) => Err(error),
                        Ok(target) => {
                            let apply = match &target {
                                delegation::ApplyTarget::Task(task) => self.prepare_task_apply(
                                    &turn.working_dir,
                                    &turn.session_id,
                                    task,
                                    &context.roots,
                                ),
                                delegation::ApplyTarget::Merge(merge) => {
                                    self.prepare_merge_apply(
                                        &turn.working_dir,
                                        &turn.session_id,
                                        merge,
                                        &context.roots,
                                        &run.cancel,
                                    )
                                    .await
                                }
                            };
                            apply.and_then(|apply| match apply {
                                Some(apply) => executor.prepared_task_apply(&context, apply),
                                None => Ok(PreparedTool::ReadOnly(target.no_changes())),
                            })
                        }
                    }
                } else if let Some(value) = read_ahead.take(id, &args) {
                    // Read together with the read call before it.
                    Ok(PreparedTool::ReadOnly(value))
                } else {
                    // A read no hook of the user watches is read together with the reads that
                    // follow it directly. A hook's `ask` on this call reads it alone.
                    let following = if context.force_card {
                        Vec::new()
                    } else {
                        read_batch::following(calls, call_index, |tool| {
                            clients
                                .snapshot
                                .definitions
                                .iter()
                                .any(|d| d["function"]["name"] == tool)
                                && hookset.groups("PreToolUse", Some(tool)).is_empty()
                                && hookset.groups("PostToolUse", Some(tool)).is_empty()
                        })
                    };
                    if following.is_empty() {
                        executor.prepare(&context, name, &args).await
                    } else {
                        read_ahead
                            .read(&executor, &context, name, &args, following)
                            .await
                    }
                };
                let result = match prepared {
                    Ok(PreparedTool::ReadOnly(value)) => {
                        // A read-only tool shows no approval card, so a hook's `ask` fails closed.
                        if context.force_card {
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":"A hook asked for approval of this tool, which cannot show an approval card. The call was refused."},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            continue;
                        }
                        Ok(value)
                    }
                    Ok(PreparedTool::Action(mut action)) => {
                        // Resolved before the summary: the card names the variables, and a command
                        // with a secret has no rule proposal.
                        let secret_references = action.secret_references();
                        match run.secrets.resolve(&secret_references) {
                            Ok(resolved) => action.attach_secrets(resolved, run.secrets.needles()),
                            Err(error) => {
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                continue;
                            }
                        }
                        let mut preview = action.summary();
                        if let Some(worktree)=run.child.as_ref().and_then(|(_,child)|child.worktree.as_ref()) {
                            preview["workspace"]["worktreeId"] = json!(worktree.worktree_id);
                            preview["workspace"]["sourceCwd"] = json!(worktree.source_cwd);
                        }
                        // A deny rule refuses before any card and whatever the mode. It also binds
                        // a delegated child, which never uses an allow rule.
                        if matches!(name, "run_command" | "start_process") {
                            match self.rules.denying(
                                preview["command"].as_str().unwrap_or(""),
                                preview["shell"].as_str().unwrap_or(""),
                            ) {
                                Ok(Some(rule)) => {
                                    let error = format!(
                                        "A deny rule refuses this command (`{}`). It was not run. Do not try to reach the same result another way; tell the user.",
                                        rule.prefix
                                    );
                                    emit(
                                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                        None,
                                    )?;
                                    continue;
                                }
                                Ok(None) => {}
                                Err(notice) => {
                                    if !run.rule_notice.swap(true, Ordering::SeqCst) {
                                        emit(
                                            json!({"type":"permission_rule_notice","message":notice}),
                                            None,
                                        )?;
                                    }
                                }
                            }
                            let refused = self.headless_policy().and_then(|policy| {
                                policy.refusing_command(
                                    name,
                                    preview["command"].as_str().unwrap_or(""),
                                    preview["shell"].as_str().unwrap_or(""),
                                )
                            });
                            if let Some(entry) = refused {
                                let error = format!(
                                    "This run's command line refuses this command (--disallowed-tools {}). It was not run. Do not try to reach the same result another way; say so at the end.",
                                    entry.text
                                );
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                continue;
                            }
                        }
                        if project_rules && !rules_truncated {
                            let mut targets = tools::patch::targets(&preview);
                            targets.extend(preview["path"].as_str().or_else(|| preview["cwd"].as_str()));
                            let missing = targets.iter().find_map(|target| {
                                prompt::missing_rule(
                                    &turn.roots,
                                    std::path::Path::new(target),
                                    &delivered_rules,
                                )
                            });
                            {
                                if let Some(missing) = missing {
                                    for target in &targets {
                                        tools::paths::record_touched(
                                            &context,
                                            &turn.roots,
                                            std::path::Path::new(target),
                                        );
                                    }
                                    let error = format!(
                                        "Project rules for {} were not loaded before this change. No change was made. The next request includes those rules; re-evaluate the change and call the tool again if it is still correct.",
                                        missing.display()
                                    );
                                    emit(
                                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                        None,
                                    )?;
                                    continue;
                                }
                            }
                        }
                        let command_key = if matches!(name, "run_command" | "start_process") {
                            Some(policy::command_grant_key(&preview))
                        } else {
                            None
                        };
                        // A Git write's grant is the exact tool, cwd, paths, message and branch;
                        // a changed commit message is a new approval.
                        let git_key = matches!(
                            name,
                            "git_add" | "git_commit" | "git_create_branch" | "git_switch"
                        )
                        .then(|| tools::git::grant_key(&preview));
                        let web_key = (name == "web_fetch")
                            .then(|| preview["host"].as_str().unwrap_or("").to_owned());
                        // A search grant belongs to one set of services (providers in order, page
                        // reader, ranker, which of them send a key): changing any asks again.
                        let search_key = (name == "web_search")
                            .then(|| preview["grantKey"].as_str().unwrap_or("").to_owned());
                        let grant = match name {
                            "edit_file" | "write_file" | "apply_patch" | "apply_task_result" => {
                                Some(GrantKind::Edits)
                            }
                            "run_command" | "start_process" => {
                                command_key.as_deref().map(GrantKind::Command)
                            }
                            "git_add" | "git_commit" | "git_create_branch" | "git_switch" => {
                                git_key.as_deref().map(GrantKind::Git)
                            }
                            "web_fetch" => web_key.as_deref().map(GrantKind::Web),
                            "web_search" => search_key.as_deref().map(GrantKind::WebSearch),
                            _ => None,
                        };
                        let git_metadata = touches_git_metadata(&preview);
                        let hardlinked = preview["hardlinked"] == true
                            || preview["path"].as_str().is_some_and(has_multiple_links);
                        let is_command =
                            matches!(name, "run_command" | "start_process");
                        // A prefix rule answers a bounded command the user was shown. A background
                        // process keeps running after the turn, which is a different consent, so a
                        // rule never covers `start_process` and its card never creates one. A command
                        // that receives a secret is always the user's own decision.
                        let rule_tool = name == "run_command" && secret_references.is_empty();
                        // The user's approval mode for this kind of tool (Settings › Permissions ›
                        // Tool approvals), read once. A broken file is the default card and one
                        // notice; `ask` ignores a chat grant made earlier.
                        let tool_group = tool_approvals::group_of(name);
                        let saved_key = web_key.as_deref().or(search_key.as_deref());
                        let tool_policy = tool_group
                            .map(|group| {
                                tool_approvals::policy(
                                    &self.rules,
                                    group,
                                    saved_key,
                                    run.child.is_some(),
                                )
                            })
                            .unwrap_or_default();
                        if let Some(notice) = &tool_policy.notice {
                            if !run.rule_notice.swap(true, Ordering::SeqCst) {
                                emit(
                                    json!({"type":"permission_rule_notice","message":notice}),
                                    None,
                                )?;
                            }
                        }
                        let session_granted = !tool_policy.asks_every_time()
                            && grant.as_ref().is_some_and(|kind| {
                                self.granted(&turn.session_id, kind, &turn.roots)
                            });
                        let saved_granted = tool_policy.saved;
                        let mut allowed_by_rule: Option<String> = None;
                        // Hooks can only tighten: a hook's `ask` forces the card below even when a
                        // session grant or a prefix rule would have skipped it.
                        let bypass = run.bypass();
                        // Memory for every chat outlives the chat and reaches every project, so its
                        // card is never skipped: not by full-access mode, a grant (there is none for
                        // it), a prefix rule or a console run's `--allowed-tools`. A save to the
                        // project's own memory needs no card in any mode (the chat shows it with
                        // Undo), unless this turn has read something from outside the project since
                        // the user's message: what a web page, an MCP server, the screen or a
                        // delegated task returned must not become a lasting instruction unseen.
                        let memory_tool = matches!(name, "set_memory" | "delete_memory");
                        let memory_outside = memory_tool
                            && preview["scope"] == "project"
                            && memory::tainted(&lock(journal).records);
                        // A folder that copied another project's remote writes that project's memory:
                        // the card names what is shared, and only the user's answer confirms the folder.
                        let memory_shared = memory_tool
                            && preview["scope"] == "project"
                            && preview["sharedWith"].is_object();
                        let always_card = memory_tool
                            && (preview["scope"] != "project" || memory_outside || memory_shared);
                        // With a goal working nobody may be there to answer, and the run must not
                        // stop on a card: the save waits in Settings, and the model is told.
                        if always_card
                            && goal::current(lock(journal).of_kinds(goal::KINDS))
                                .is_some_and(|goal| goal.working())
                        {
                            let content = match self.memory.wait_for_user(&preview, &turn.session_id) {
                                Ok(_) => json!({"status":"waiting_for_user","key":preview["key"],"message":"Nothing was saved yet. This change of memory needs the user's answer, and it now waits for them in Settings › Memory. Go on with the work; do not call the tool again for it."}),
                                Err(error) => json!({"error":error}),
                            };
                            let is_error = content.get("error").is_some();
                            let mut event = json!({"type":"tool_result","toolCallId":id,"name":name,"content":content,"isError":is_error});
                            if is_error {
                                event["outcome"] = json!("not_started");
                            }
                            emit(event, None)?;
                            continue;
                        }
                        let mut automatic = !always_card
                            && !context.force_card
                            && (memory_tool
                                || policy::may_skip_approval(
                                    session_granted || saved_granted || bypass,
                                    git_metadata,
                                    hardlinked,
                                ));
                        // User-created prefix rules are the second automatic path. A broken rules
                        // file never matches and never widens anything: it only shows one notice.
                        // Delegated children never use a rule: their own card is the documented
                        // guarantee, and a global rule must not quietly replace it.
                        if !automatic
                            && !context.force_card
                            && rule_tool
                            && !git_metadata
                            && !hardlinked
                            && run.child.is_none()
                        {
                            let shell = preview["shell"].as_str().unwrap_or("");
                            let cwd = std::path::Path::new(preview["cwd"].as_str().unwrap_or(""));
                            let environment =
                                preview["environmentSha256"].as_str().unwrap_or("");
                            let text = preview["command"].as_str().unwrap_or("");
                            let rule_context = policy::RuleContext {
                                shell,
                                roots: &turn.roots,
                                cwd,
                                environment_sha256: environment,
                                command: text,
                                network_allowed: false,
                            };
                            if let Some(rule) =
                                self.session_rule(&turn.session_id, &rule_context)
                            {
                                allowed_by_rule = Some(rule.prefix);
                                automatic = true;
                            } else {
                                match self.rules.matching(&rule_context) {
                                    Ok(Some(rule)) => {
                                        allowed_by_rule = Some(rule.prefix);
                                        automatic = true;
                                    }
                                    Ok(None) => {}
                                    Err(notice) => {
                                        if !run.rule_notice.swap(true, Ordering::SeqCst) {
                                            emit(
                                                json!({"type":"permission_rule_notice","message":notice}),
                                                None,
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                        // A console run's `--allowed-tools` is the user's own answer for that run,
                        // given before it started, so what it names goes without the card nobody is
                        // there to answer. It binds a child of the run too. Like a rule it never
                        // covers changes under .git, a hard-linked file or a command with a secret,
                        // and a command it allows runs without network.
                        let mut allowed_by_command_line = None;
                        if !automatic
                            && !always_card
                            && !context.force_card
                            && secret_references.is_empty()
                            && policy::may_skip_approval(true, git_metadata, hardlinked)
                        {
                            let command = is_command.then(|| {
                                (
                                    preview["command"].as_str().unwrap_or(""),
                                    preview["shell"].as_str().unwrap_or(""),
                                )
                            });
                            if let Some(entry) = self
                                .headless_policy()
                                .and_then(|policy| policy.allowing(&[name], command))
                            {
                                allowed_by_command_line = Some(entry.text.clone());
                                automatic = true;
                            }
                        }
                        let request = uuid::Uuid::new_v4().to_string();
                        let mut remember_session = false;
                        let mut keep_every_chat = false;
                        let mut offered_grant: Option<tool_approvals::SavedGrant> = None;
                        let mut chosen_rule = None;
                        let mut network = false;
                        let mut decline_reason = None;
                        let approved = if automatic {
                            let mut granted = json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":name,"preview":preview,"scope":"session"});
                            if saved_granted && !session_granted {
                                granted["scope"] = json!("saved");
                            }
                            if let Some(rule) = &allowed_by_rule {
                                granted["scope"] = json!("rule");
                                granted["rule"] = json!(rule);
                            }
                            if let Some(entry) = &allowed_by_command_line {
                                granted["scope"] = json!("commandLine");
                                granted["rule"] = json!(entry);
                            }
                            if memory_tool {
                                granted["scope"] = json!("memory");
                            } else if bypass {
                                if !session_granted && !saved_granted {
                                    granted["scope"] = json!("mode");
                                }
                                // The card's network checkbox is the only other way to allow it,
                                // and with no card a build that needs it could never run, unless
                                // the user turned that off (`fullAccessNetwork`).
                                network = cfg!(windows)
                                    && is_command
                                    && crate::native::sandbox::full_access_network(&self.data_dir);
                                granted["network"] = json!(network);
                            }
                            emit(granted, None)?;
                            true
                        } else {
                            let (tx, rx) = oneshot::channel();
                            let command = rule_tool.then(|| CommandApproval {
                                shell: preview["shell"].as_str().unwrap_or_default().to_owned(),
                                roots: turn
                                    .roots
                                    .iter()
                                    .map(|root| root.to_string_lossy().into_owned())
                                    .collect(),
                                environment_sha256: preview["environmentSha256"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_owned(),
                                command: preview["command"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_owned(),
                            });
                            // Only an exact MCP, web or search identity can be kept for every chat;
                            // the card offers it exactly when the answer may use it.
                            offered_grant = tool_policy.offer(
                                tool_group,
                                saved_key,
                                tool_approvals::label_for(name, &preview),
                            );
                            *lock(&run.pending) = Some(Pending {
                                request: request.clone(),
                                call: id.into(),
                                sender: tx,
                                command,
                                secret: false,
                                saved: offered_grant.clone(),
                            });
                            if bypass {
                                preview["askReason"] = if memory_outside {
                                    json!("memoryOutside")
                                } else if memory_shared {
                                    json!("memoryShared")
                                } else if always_card {
                                    json!("memory")
                                } else {
                                    json!(policy::bypass_card_reason(
                                        context.force_card,
                                        git_metadata,
                                        hardlinked,
                                    ))
                                };
                            }
                            // What the card reads of the user's settings travels on the emitted card
                            // only, not in the preview the journal keeps as the action's identity.
                            let mut card = preview.clone();
                            if let Some(mode) = tool_policy.card_mode() {
                                card["approvalMode"] = json!(mode);
                            }
                            if offered_grant.is_some() {
                                card["mayAllowEveryChat"] = json!(true);
                            }
                            emit(
                                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":name,"arguments":args,"preview":card}),
                                None,
                            )?;
                            let decision = tokio::select! {_ = provider::cancelled(&run.cancel)=>None,decision=rx=>decision.ok()};
                            lock(&run.pending).take();
                            let approved = decision.as_ref().is_some_and(|answer| answer.approved);
                            remember_session = decision.as_ref().is_some_and(|answer| {
                                ((answer.session && !tool_policy.asks_every_time())
                                    || tool_policy.remembers_for_chat())
                                    && answer.approved
                            });
                            keep_every_chat = decision.as_ref().is_some_and(|answer| {
                                answer.approved && (answer.always || tool_policy.saves_on_approval())
                            });
                            network = approved
                                && cfg!(windows)
                                && is_command
                                && decision.as_ref().is_some_and(|answer| answer.network);
                            if let Some(answer) = decision {
                                decline_reason = answer.reason;
                                chosen_rule =
                                    answer.rule.map(|rule| (rule, answer.rule_all_chats));
                            }
                            emit(
                                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved,"network":network,"cancelled":run.cancel.load(Ordering::SeqCst)}),
                                None,
                            )?;
                            approved
                        };
                        if approved {
                            // Network is part of the exact approval tuple: the intent, the journal
                            // and the grant identity all carry it, and the sandbox is created with
                            // the capability only for this run.
                            if network {
                                action.allow_network();
                                crate::native::sandbox::allow_network(&mut preview["sandbox"]);
                            }
                            if let Some((rule, all_chats)) = chosen_rule {
                                if all_chats {
                                    if let Err(error) = self.rules.add(rule).await {
                                        emit(
                                            json!({"type":"permission_rule_notice","message":error}),
                                            None,
                                        )?;
                                    }
                                } else {
                                    self.remember_rule(&turn.session_id, rule, &turn.roots);
                                }
                            }
                            if keep_every_chat {
                                if let Some(saved) = &offered_grant {
                                    if let Err(error) = self
                                        .rules
                                        .save_grant(saved.group, &saved.key, &saved.label)
                                        .await
                                    {
                                        emit(
                                            json!({"type":"permission_rule_notice","message":error}),
                                            None,
                                        )?;
                                    }
                                }
                            }
                            if remember_session {
                                if is_command {
                                    let key = policy::command_grant_key(&preview);
                                    self.remember(
                                        &turn.session_id,
                                        &GrantKind::Command(&key),
                                        &turn.roots,
                                    );
                                } else if let Some(grant) = &grant {
                                    self.remember(&turn.session_id, grant, &turn.roots);
                                }
                            }
                        }
                        if approved {
                            if let Some((group,child))=&run.child{group.status(child,"waiting_workspace")?;}
                            let (exclusive,shared)=run.child.as_ref().map(|(_,child)|child.effect_scope(action.child_effect())).unwrap_or_else(||(context.roots.clone(),Vec::new()));
                            effect_lease=Some(self.effects.acquire(&exclusive,&shared,&run.cancel).await?);
                            if let Some((group,child))=&run.child{group.safe()?;group.status(child,"running")?;}
                            if let Some(group)=run.group(){group.safe()?;}
                            context.plan_mode = run.plan_mode();
                            cancelled(run)?;
                            if let Some(content) = stale_approval(context.plan_mode && !action.allowed_in_plan_mode(), &turn.roots) {
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":content,"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                continue;
                            }
                            if let Some((_,child))=&run.child {
                                if !child.on_prepared_worktree(&self.worktrees,&turn.roots[0])? {return Err("Approved child worktree changed".into());}
                            }
                            // Durable intent precedes every side effect. No automatic retries.
                            emit(
                                json!({"type":"tool_intent","toolCallId":id,"name":name,"arguments":args,"preview":preview}),
                                None,
                            )?;
                            emit(
                                json!({"type":"tool_started","toolCallId":id,"name":name}),
                                None,
                            )?;
                            if !journal_saved(run, journal).await {
                                emit(
                                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":"The turn was stopped while the journal waited for the disk; this action did not run."},"isError":true,"outcome":"not_started"}),
                                    None,
                                )?;
                                return Err("Cancelled".into());
                            }
                            let (dir, intent_seq) = {
                                let j = lock(journal);
                                (
                                    j.dir.clone(),
                                    j.records
                                        .iter()
                                        .rev()
                                        .find(|r| r["event"]["type"] == "tool_intent")
                                        .unwrap()["seq"]
                                        .as_u64()
                                        .unwrap(),
                                )
                            };
                            context.checkpoint = Some(checkpoints::MutationContext {
                                dir,
                                session_id: turn.session_id.clone(),
                                run_id: run.id.clone(),
                                tool_call_id: id.into(),
                                turn_seq,
                                intent_seq,
                            });
                            // A search is approved for one provider and one current setting: re-read
                            // it after the wait, so one turned off or changed while the card was
                            // open cannot still run.
                            context.web_search = self.web_search.search();
                            // One use: spent here, so a declined card leaves the reference alive.
                            run.secrets.consume(&secret_references);
                            executor.execute(&context, *action).await
                        } else {
                            Err(match decline_reason {
                                Some(reason) => format!("The user declined this tool action and said: {reason}"),
                                None => "The user declined this tool action.".into(),
                            })
                        }
                    }
                    Err(error) => Err(error),
                };
                let result = match result {
                    Ok(mut value)
                        if run.group().is_none()
                            && value["inspectionRequired"] != true
                            && matches!(
                                value["termination"].as_str(),
                                Some("timed_out" | "output_limit")
                            ) =>
                    {
                        value["inspectionRequired"] = json!(true);
                        value["notice"] = json!("The command was stopped after a timeout or output limit. Partial local effects may exist; inspect the files and the complete saved output before retrying. Do not repeat the same command unchanged.");
                        Ok(value)
                    }
                    // The user pressed Stop in a plain chat: they know the command was stopped, so
                    // its card says so and no warning is raised. The model still reads the notice
                    // before it acts on the next message. A delegated run keeps the uncertain path
                    // below, which its parent's group relies on.
                    Ok(mut value)
                        if run.group().is_none()
                            && run.child.is_none()
                            && value["inspectionRequired"] != true
                            && value["termination"] == "cancelled" =>
                    {
                        value["inspectionRequired"] = json!(true);
                        value["notice"] = json!("The user stopped the turn while this command ran, and the command was ended. Partial local effects may exist; inspect the files and the complete saved output before running it again.");
                        Ok(value)
                    }
                    other => other,
                };
                let interrupted = result.as_ref().is_ok_and(|v| {
                    v.get("termination").is_some_and(|v| !v.is_null())
                        && v["inspectionRequired"] != true
                }) || result.as_ref().is_err_and(|e| tools::uncertain_error(e));
                if interrupted {
                    let captured=result.as_ref().cloned().unwrap_or_else(|error|json!({"error":error}));
                    let notice=format!("A dispatched native action has possible partial effects (termination: {}). Inspect its complete original output and checkpoint before acting; it will not be replayed. {}",captured["termination"],result.as_ref().err().map(String::as_str).unwrap_or(""));
                    emit(json!({"type":"delegation_effect_uncertain","toolCallId":id,"message":notice}),None)?;
                    emit(json!({"type":"tool_result","toolCallId":id,"name":name,"content":captured,"isError":true,"outcome":"unknown"}),None)?;
                    if let Some(group)=run.group(){group.cancel_all();run.cancel.store(true,Ordering::SeqCst);}
                    // A broken file ledger stops everything. An unknown outcome alone is on record,
                    // and the model is told to inspect it; a plain turn goes on from there.
                    let fatal = result.as_ref().is_err_and(|error| error.starts_with("CHECKPOINT_FATAL:"));
                    if !fatal && run.group().is_none() && run.child.is_none() {
                        break;
                    }
                    return Err(result.as_ref().err().cloned().unwrap_or_else(||"Native action outcome is uncertain".into()));
                }
                let inspection = result
                    .as_ref()
                    .is_ok_and(|v| v["inspectionRequired"] == true);
                let is_error = result.is_err() || inspection;
                if let Err(error) = &result {
                    if error.starts_with("CHECKPOINT_FATAL:") {
                        return Err(error.clone());
                    }
                }
                let value = match result {
                    Ok(v) => {
                        if let Some(mutation) = v["checkpointMutationId"].as_str() {
                            emit(
                                json!({"type":"checkpoint_recorded","checkpointId":run.id,"mutationId":mutation,"toolCallId":id}),
                                None,
                            )?;
                        }
                        v
                    }
                    Err(e) => json!({"error":e}),
                };
                let response = value.clone();
                let mut event = json!({"type":"tool_result","toolCallId":id,"name":name,"content":value,"isError":is_error});
                if inspection {
                    event["outcome"] = json!(if response["mayStillBeRunning"] == true {
                        "unknown"
                    } else {
                        "terminated"
                    });
                }
                emit(event, None)?;
                // A save to the project's memory is shown in the chat, with Undo.
                if name == "set_memory" && !is_error {
                    if let Some(saved) = response["saved"].as_array().filter(|saved| !saved.is_empty())
                    {
                        emit(
                            json!({"type":"memory_saved","source":"chat","entries":saved}),
                            None,
                        )?;
                    }
                }
                self.hook_post_tool(&hook_context, name, &args, id, &response)
                    .await;
                cancelled(run)?;
                drop(effect_lease);
                if run.cancel.load(Ordering::SeqCst){return Err("Cancelled".into());}
            }
        }
        }.await;
        #[cfg(test)]
        {
            let hook = lock(&self.before_native_cleanup).remove(&turn.session_id);
            if let Some((entered, release)) = hook {
                let _ = entered.send(());
                let _ = release.await;
            }
        }
        self.mcp.release(&mut clients).await;
        result
    }
}

#[cfg(test)]
mod grant_tests {
    use super::*;

    /// The journal line speaks of the disk below a gibibyte free, and the refusal keeps its fields.
    #[test]
    fn the_journal_watch_speaks_of_the_disk_only_when_it_is_nearly_full() {
        assert_eq!(low_space(Some(LOW_SPACE), 5), None);
        assert_eq!(low_space(None, 5), None);
        let low = low_space(Some(LOW_SPACE - 1), 5);
        assert_eq!(
            low,
            Some(LowSpace {
                free: LOW_SPACE - 1,
                journal: 5
            })
        );

        let payload = journal_status_payload("chat", None, low, false);
        assert_eq!(payload["holding"], false);
        assert_eq!(payload["lowSpace"], true);
        assert_eq!(payload["freeBytes"], LOW_SPACE - 1);
        assert_eq!(payload["journalBytes"], 5);

        let held = store::HeldStatus {
            records: 2,
            bytes: 10,
            error: Some("disk full".into()),
        };
        let payload = journal_status_payload("chat", Some(&held), None, true);
        assert_eq!(payload["holding"], true);
        assert_eq!(payload["records"], 2);
        assert_eq!(payload["stopped"], true);
        assert!(!payload.contains_key("lowSpace"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("journal.jsonl"), "{}\n").unwrap();
        // This machine's disk decides whether it is low; when it is, the journal's size is right.
        if let Some(low) = look_at_space(dir.path()) {
            assert_eq!(low.journal, 3);
        }
    }

    /// D10: the temporary folders of a branch or an import, and a snapshot's index, that a crash left
    /// were never removed.
    #[test]
    fn what_a_crash_left_is_removed_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        for name in [".a.fork", ".b.import", "c", ".d.fork.keep"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
            std::fs::write(dir.path().join(name).join("journal.jsonl"), "{}").unwrap();
        }
        std::fs::write(dir.path().join("index-1"), "x").unwrap();
        let ours = |name: &str| {
            name.starts_with("index-")
                || name.starts_with('.') && (name.ends_with(".fork") || name.ends_with(".import"))
        };
        // A young one may belong to an operation that is still running.
        remove_leftovers(dir.path(), LEFTOVER_AGE, ours);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 5);
        remove_leftovers(dir.path(), std::time::Duration::ZERO, ours);
        let mut left = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        left.sort();
        assert_eq!(left, [".d.fork.keep", "c"].map(String::from).to_vec());
    }

    /// A search grant belongs to exactly one provider, so switching provider asks again.
    #[test]
    fn a_web_search_grant_is_bound_to_its_provider() {
        let roots = vec![PathBuf::from("/w")];
        let mut grants = SessionGrants::default();
        grants.allow(&GrantKind::WebSearch("exa"), &roots);
        assert!(grants.allows(&GrantKind::WebSearch("exa"), &roots));
        assert!(!grants.allows(&GrantKind::WebSearch("tavily"), &roots));
        // It is not a page fetch for that host either.
        assert!(!grants.allows(&GrantKind::Web("exa"), &roots));
        // A grant never travels to another workspace.
        assert!(!grants.allows(&GrantKind::WebSearch("exa"), &[PathBuf::from("/other")]));
    }
}

#[cfg(test)]
mod hard_link_tests {
    use super::has_multiple_links;

    /// A file with a second name into it always asks for approval, so this has to answer on every
    /// platform the app ships on, Windows included.
    #[test]
    fn one_name_is_a_single_link_and_two_names_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.txt");
        std::fs::write(&first, "x").unwrap();
        assert!(!has_multiple_links(&first.to_string_lossy()));
        let second = dir.path().join("second.txt");
        std::fs::hard_link(&first, &second).unwrap();
        assert!(has_multiple_links(&first.to_string_lossy()));
        assert!(has_multiple_links(&second.to_string_lossy()));
        // A missing path is not a hard link, as the unix branch answers for a missing file.
        assert!(!has_multiple_links(
            &dir.path().join("missing.txt").to_string_lossy()
        ));
    }
}
