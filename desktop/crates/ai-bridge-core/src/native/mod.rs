//! AI Bridge's in-process model/tool loop. External agent adapters remain independent.
mod apply;
pub mod checkpoints;
pub mod commands;
pub mod compaction;
pub mod config;
pub mod delegation;
mod fork;
pub mod goal;
pub mod hooks;
#[cfg(test)]
mod integration_tests;
#[cfg(test)]
mod live_eval_tests;
pub mod mcp;
mod permission_rules;
mod policy;
pub mod processes;
pub mod prompt;
pub mod provider;
mod revert;
pub(crate) mod sandbox;
pub(crate) mod search;
pub mod skills;
pub mod store;
pub mod system_prompt;
pub mod tools;
mod turn_recovery;
mod user_files;
pub mod web_search;
mod workspace;
pub mod worktrees;
use crate::{
    protocol::MessageType,
    recovery::MAX_OUTPUT_ATTEMPTS,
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
    /// The fully bound rule `answer_inner` built after checking the user's prefix against the
    /// pending command. The turn persists it; nothing else ever creates one.
    pub rule: Option<policy::CommandRule>,
    pub rule_all_chats: bool,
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
/// The user's answer to one pending permission request.
pub(crate) struct PermissionAnswer<'a> {
    pub run: &'a str,
    pub request: &'a str,
    pub call: &'a str,
    pub approved: bool,
    pub session: bool,
    /// Allow network for this exact command (Windows only; a rule never carries it).
    pub network: bool,
    /// `(prefix, all_chats)` for a command prefix rule the user typed.
    pub rule: Option<(String, bool)>,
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
}
impl SessionGrants {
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
    limiter: crate::tasks::TaskLimiter,
    done: AtomicBool,
    budget_exhausted: AtomicBool,
    /// A waiting message was sent now ([`NativeRuntime::steer`]): this turn ends at its next boundary.
    steered: AtomicBool,
    /// One notice per run when the global rules file is unreadable; it is never fatal.
    rule_notice: AtomicBool,
    /// Directories the model has read, listed, searched, edited or run a command in this turn.
    /// Nested project rules are loaded only for these directories.
    touched_dirs: Arc<Mutex<HashSet<PathBuf>>>,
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
    Ok((bytes, encoding))
}

/// Everything an attachment must satisfy, in one place: `admit_native` runs this before it
/// acknowledges a send, and [`save_attachments`] runs it again before writing, so a refusal is an
/// error on that send instead of a turn that starts and fails afterwards. Image *bytes* are the
/// store's business (it decodes them anyway); this checks the declared type and that data is there.
pub(crate) fn validate_attachments(attachments: &[Value]) -> Result<(), String> {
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
                let (bytes, _) = read_text_file(source)?;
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
            _ => return Err("Unsupported attachment type.".into()),
        }
    }
    Ok(())
}

/// Store image and text-file attachments. The journal keeps only the relative stored path, MIME
/// type or text encoding, SHA-256 and byte count; the exact bytes live in the session folder.
fn save_attachments(
    journal: &Mutex<store::Journal>,
    attachments: &[Value],
) -> Result<Vec<Value>, String> {
    validate_attachments(attachments)?;
    if attachments.is_empty() {
        return Ok(vec![]);
    }
    let dir = lock(journal).dir.clone();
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
                saved.push(json!({
                    "type":"file",
                    "fileName":attachment["fileName"].as_str().unwrap_or("file.txt"),
                    "sourcePath":source,
                    "encoding":encoding_name(encoding),
                    "path":format!("files/{file_name}"),
                    "sha256":hash,
                    "bytes":bytes.len(),
                }));
            }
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

fn has_multiple_links(path: &str) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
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
    pub hooks: hooks::Hooks,
    pub system_prompt: system_prompt::SystemPrompt,
    pub web_search: web_search::WebSearch,
    pub mcp: mcp::NativeMcp,
    pub store: store::Store,
    sessions: Arc<LiveSessions>,
    tasks: Arc<RuntimeTasks>,
    runs: Mutex<HashMap<String, Arc<Run>>>,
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
    grants: Mutex<HashMap<String, SessionGrants>>,
    rules: permission_rules::RuleStore,
    pub(crate) task_applies: apply::Applies,
    pub(crate) task_reverts: crate::native::revert::Reverts,
    budgets: Mutex<HashMap<String, (String, crate::chat::context_budget::ContextBudget)>>,
    /// The chats whose `SessionStart` hooks already ran in this app run.
    hook_sessions: Mutex<HashSet<String>>,
    data_dir: PathBuf,
    toolchain_home: Option<PathBuf>,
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
    pub fn new(paths: &Paths, sessions: Arc<LiveSessions>, tasks: Arc<RuntimeTasks>) -> Arc<Self> {
        Arc::new(Self {
            config: config::ProviderConfig::new(paths),
            commands: commands::Commands::new(paths),
            skills: skills::Skills::new(paths),
            hooks: hooks::Hooks::new(paths),
            system_prompt: system_prompt::SystemPrompt::new(paths),
            web_search: web_search::WebSearch::new(paths),
            mcp: mcp::NativeMcp::new(paths),
            store: store::Store::new(paths),
            sessions,
            tasks,
            runs: Mutex::new(HashMap::new()),
            checkpoints: checkpoints::Checkpoints::new(paths),
            compaction: compaction::Compactions::default(),
            groups: Mutex::default(),
            effects: Arc::default(),
            worktrees: worktrees::Worktrees::new(paths),
            processes: Arc::new(processes::Processes::new()),
            admission: Mutex::default(),
            goal_outages: Mutex::default(),
            grants: Mutex::default(),
            rules: permission_rules::RuleStore::new(paths),
            task_applies: Default::default(),
            task_reverts: Default::default(),
            budgets: Mutex::default(),
            hook_sessions: Mutex::default(),
            data_dir: paths.data_dir().to_path_buf(),
            toolchain_home: Some(paths.home().to_path_buf()),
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
        })
    }
    pub fn active(&self, id: &str) -> bool {
        lock(&self.runs).contains_key(id)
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
    /// Delete exactly one global rule. A file that cannot be read is refused, never rewritten.
    pub(crate) async fn delete_permission_rule(&self, id: &str) -> Result<(), String> {
        self.rules.delete(id).await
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
        self.stop_goal_outages();
        self.mcp.stop_all();
        self.compaction.stop_all(self);
        self.processes.stop_all();
        for r in lock(&self.runs).values() {
            r.interrupt();
        }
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
                self.processes.read(&turn.session_id, process_id()?, cursor)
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
            for record in &owner.records {
                let event = &record["event"];
                let Some(id) = event["processId"].as_str() else {
                    continue;
                };
                match event["type"].as_str() {
                    Some("process_started") => started.push(id.to_owned()),
                    Some("process_ended") => {
                        ended.insert(id.to_owned());
                    }
                    _ => {}
                }
            }
            (started, ended)
        };
        for id in started {
            if ended.contains(&id) || self.processes.contains(&id) {
                continue;
            }
            self.emit(
                journal,
                run,
                json!({
                    "type": "process_ended",
                    "processId": id,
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
                run,
                request,
                call,
                approved,
                session,
                network: false,
                rule: None,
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
            network,
            rule,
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
        let mut decision = Decision {
            approved,
            session,
            network,
            rule: None,
            rule_all_chats: false,
        };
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
                policy::command_words(&template.command),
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
    pub fn forget_grants(&self, session: &str) {
        lock(&self.grants).remove(session);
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
        if let Some(current) = current {
            if let Some((group, child)) = &current.child {
                group.observe(child, &record)?;
            } else if uncertain {
                if let Some(group) = current.group() {
                    group.cancel_all();
                }
            } else if matches!(
                record["event"]["type"].as_str(),
                Some("provider_request" | "usage")
            ) {
                if let Some(group) = current.group() {
                    group.observe_parent()?;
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
            turn.roots = tools::paths::canonical_roots(&turn.roots)?;
            if child.is_none() {
                self.reconcile_native_delegation(&turn.working_dir, &turn.session_id)?;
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
            let activation = lock(&self.admission);
            self.checkpoints
                .reconcile(self, &turn.working_dir, &turn.session_id, &turn.roots)?;
            if child.is_none() {
                self.store
                    .ensure_root(&turn.working_dir, &turn.session_id)?;
            }
            let profile = match &child {
                Some((group, _)) => group.profile.clone(),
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
            let journal = match &child {
                Some((_, child)) => child.journal.clone(),
                None => Arc::new(Mutex::new(
                    self.store.open(&turn.working_dir, &turn.session_id)?,
                )),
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
                limiter: self.tasks.limiter().clone(),
                done: AtomicBool::new(false),
                budget_exhausted: AtomicBool::new(false),
                steered: AtomicBool::new(false),
                rule_notice: AtomicBool::new(false),
                touched_dirs: Arc::new(Mutex::new(HashSet::new())),
            });
            lock(&self.runs).insert(turn.session_id.clone(), Arc::clone(&run));
            drop(activation);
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
                        child.as_ref().map(|(g, _)| {
                            format!("{}\0{}", lock(&g.journal).dir.display(), g.root_run)
                        }),
                    )
                    .map_err(|e| e.0)?;
            }
            use futures_util::FutureExt;
            let result =
                std::panic::AssertUnwindSafe(self.run_loop(&turn, &run, &journal, &profile))
                    .catch_unwind()
                    .await
                    .unwrap_or_else(
                        |_| Err("Native model loop panicked; execution stopped".into()),
                    );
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
            if let Err(error) = &result {
                if !cancelled {
                    let _ = self.emit(
                        &journal,
                        &run.id,
                        json!({"type":"error","message":error}),
                        None,
                    );
                }
            }
            let group_ended = run
                .group()
                .map(|group| group.finish(status))
                .unwrap_or(Ok(()));
            let ended = self.emit(
                &journal,
                &run.id,
                json!({"type":"turn_ended","status":status}),
                None,
            );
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
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        profile: &Arc<config::Profile>,
    ) -> Result<(), String> {
        let emit = |event, raw| self.emit(journal, &run.id, event, raw);
        let interrupted = {
            let j = lock(journal);
            j.records
                .iter()
                .rev()
                .find(|r| r["event"]["type"] == "turn_started")
                .filter(|started| {
                    !j.records.iter().any(|r| {
                        r["runId"] == started["runId"] && r["event"]["type"] == "turn_ended"
                    })
                })
                .and_then(|r| r["runId"].as_str())
                .map(str::to_owned)
        };
        if let Some(old_run) = interrupted {
            self.emit(journal,&old_run,json!({"type":"error","message":"The previous run was interrupted. Tool outcomes may be unknown; mutations will not be replayed."}),None)?;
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
        // Parsed once per turn start, from one read of the bytes the grant digest was computed on.
        let hookset = self.hooks.for_turn();
        let new_chat = lock(journal)
            .records
            .iter()
            .all(|record| record["event"]["type"] != "turn_started");
        let saved_attachments = save_attachments(journal, &turn.attachments)?;
        let mut started = json!({"type":"turn_started","messageId":turn.message_id,"content":turn.content,"attachments":saved_attachments});
        if let Some(origin) = turn.origin {
            started["origin"] = json!(origin);
        }
        emit(started, None)?;
        if let Some(objective) = &turn.goal {
            emit(goal::set_event(objective), None)?;
        }
        // One notice per distinct text per chat: a broken or disabled file never fails a chat, and
        // the second chat of the same file is told too.
        if let Some(notice) = &hookset.notice {
            let already = lock(journal).records.iter().any(|record| {
                record["event"]["type"] == "hook_notice"
                    && record["event"]["message"] == json!(notice)
            });
            if !already {
                emit(json!({"type":"hook_notice","message":notice}), None)?;
            }
        }
        if run.child.is_none() {
            self.recover_native_results(&turn.working_dir, &turn.session_id, &run.id, journal)?;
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
            permission_mode: if run.plan_mode() { "plan" } else { "default" },
        };
        // `SessionStart` is the first turn of a chat in this app run, and root-only. Enabling hooks
        // mid-session still gives that chat its start hook, so it is only consumed when it ran.
        if run.child.is_none()
            && hookset.enabled
            && lock(&self.hook_sessions).insert(turn.session_id.clone())
        {
            let source = if new_chat { "startup" } else { "resume" };
            self.hook_session_start(&hook_context, source).await;
        }
        let turn_seq = lock(journal).records.last().unwrap()["seq"]
            .as_u64()
            .unwrap();
        let plan_mode = run.plan_mode();
        // Read once for the request's tool set and prompt. A turn that starts while search is off
        // never sees the tool; each call re-reads the setting so a turn cannot run it after the
        // user turns it off.
        let web_search_on = self.web_search.search().is_some();
        let sampling = mcp::sampling::Context {
            runtime: Arc::clone(self),
            run: Arc::clone(run),
            journal: Arc::clone(journal),
            profile: Arc::clone(profile),
        };
        let mut clients = self
            .mcp
            .connect_turn(
                &turn.roots,
                mcp::ToolsetScope {
                    plan: plan_mode,
                    web_search: run.child.is_none() && web_search_on,
                    delegated: run.child.is_some(),
                },
                run.cancel.clone(),
                Some(&sampling),
                &mut |event| emit(event, None),
            )
            .await?;
        // A delegated child never controls the screen, and plan mode only reads. Read once for the
        // tool set; each call checks the setting again, so turning it off stops a running turn.
        let computer_use = run.child.is_none() && !plan_mode && self.mcp.computer_use_on();
        if computer_use {
            let model = profile.public["model"].as_str().unwrap_or("");
            let text_only = profile.public["imageInput"] != true || self.mcp.text_only_model(model);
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
                clients.close().await;
                return Err(error);
            }
        }
        let _registrations = clients
            .snapshot
            .routes
            .values()
            .map(|r| r.server.id.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .map(|id| self.mcp.register(&id, &run.id, run.cancel.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let result=async {
        if run.child.is_none() {
            clients.snapshot.definitions.extend(delegation::definitions());
            if clients.snapshot.definitions.len()>mcp::MAX_TOOLS || json!(clients.snapshot.definitions).to_string().len()>mcp::MAX_CATALOGUE {return Err("Native toolset exceeds catalogue bounds".into());}
            clients.snapshot.seal();
        }
        if let Some((group,_))=&run.child { if Ok(clients.snapshot.generation.clone())!=group.mcp_generation || self.mcp.generation()!=group.mcp_generation {return Err("Child MCP authority changed during discovery".into());} }
        emit(clients.snapshot.event(),None)?;
        let executor = ToolExecutor::new();
        let mut seen: HashSet<String> = lock(journal)
            .records
            .iter()
            .filter(|r| r["event"]["type"] == "tool_call")
            .filter_map(|r| r["event"]["toolCallId"].as_str().map(str::to_owned))
            .collect();
        let mut compacted = false;
        let mut threshold_attempted = false;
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
            let records = &lock(journal).records;
            let start = records
                .iter()
                .rposition(|record| record["event"]["type"] == "compaction_committed")
                .map_or(0, |index| index + 1);
            records[start..]
                .iter()
                .rev()
                .find(|record| {
                    record["event"]["type"] == "usage"
                        && record["event"]["purpose"] == "chat"
                })
                .and_then(|record| {
                    let usage = &record["event"]["usage"];
                    let prompt = usage["prompt_tokens"].as_i64()?;
                    Some((
                        prompt.max(0),
                        usage["completion_tokens"].as_i64().unwrap_or(0).max(0),
                    ))
                })
        };
        budget.input_tokens = 0;
        budget.output_tokens = 0;
        budget.has_usage = false;
        if let Some((prompt, completion)) = last_usage {
            budget.input_tokens = prompt;
            budget.output_tokens = completion;
            budget.has_usage = true;
        }
        self.sessions.broadcast_to_session(
            &turn.session_id,
            MessageType::CONTEXT_BUDGET,
            budget.view().to_payload(),
            None,
        );
        let request_budget = if run.child.is_some() {
            delegation::MAX_CHILD_REQUESTS as usize
        } else {
            profile.public["requestBudget"]
                .as_u64()
                .unwrap_or(100)
                .clamp(1, 300) as usize
        };
        let mut invalid_calls = 0u32;
        let mut last_prompt: Option<PromptKey> = None;
        let mut delivered_rules: HashSet<String> = HashSet::new();
        let mut rules_truncated = false;
        let mut prompt_submitted = false;
        let mut stop_blocks = 0u8;
        let mut recovery = turn_recovery::TurnRecovery::new(self, &turn.session_id);
        // Read once per turn: the installed skills do not change mid-turn, and a stable block keeps
        // the provider prefix cache useful.
        let (skills, skipped_skills) = self.skills.for_prompt();
        for request_index in 0..request_budget {
            run.requests.store(request_index as u64+1,Ordering::SeqCst);
            if let Some(group)=run.group(){group.safe()?;}
            if let Some((group,_))=&run.child{group.safe()?;}
            if run.cancel.load(Ordering::SeqCst) {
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
            prompt_submitted = true;
            if run.gives_way() {
                return Ok(());
            }
            self.mcp.valid_turn(&clients,&turn.roots)?;
            let touched = {
                let mut dirs = lock(&run.touched_dirs).iter().cloned().collect::<Vec<_>>();
                dirs.sort();
                dirs
            };
            let prepared_prompt = prompt::build_with_skills(
                &turn.roots,
                profile.public["model"].as_str().unwrap_or(""),
                &touched,
                &skills,
            );
            let prompt_key = PromptKey {
                rules: prepared_prompt.rules.clone(),
                skipped: prepared_prompt.skipped.clone(),
                skills: prepared_prompt.skills.clone(),
                skipped_skills: skipped_skills.clone(),
                file_cap_reached: prepared_prompt.file_cap_reached,
            };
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
            let mut messages = {
                let journal = lock(journal);
                store::messages_for_turn(&journal, profile.public["imageInput"] == true)?
            };
            if let Some(text) = self.system_prompt.custom() {
                messages[0]["content"] = json!(text);
            }
            let mut extra = prepared_prompt
                .messages
                .iter()
                .skip(1)
                .cloned()
                .collect::<Vec<_>>();
            if web_search_on {
                extra.push(prompt::web_search_message());
            }
            if computer_use {
                extra.push(prompt::computer_use_message());
            }
            extra.push(prompt::mode_message(if run.plan_mode() {
                "plan"
            } else {
                "ask_before_edit"
            }));
            if run.child.is_none() {
                let active = goal::current(&lock(journal).records)
                    .filter(goal::Goal::working);
                if let Some(goal) = active {
                    extra.push(goal::system_message(&goal));
                }
            }
            messages.splice(1..1, extra);
            if !threshold_attempted
                && !compacted
                && run.child.is_none()
                && run.group().is_none()
                && budget.should_compact(0)
            {
                threshold_attempted = true;
                match self
                    .compaction
                    .automatic(self, journal, run.cancel.clone(), profile, "threshold")
                    .await
                {
                    Ok(()) => {
                        compacted = true;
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
            let attempted = loop {
                streamed.store(false, Ordering::SeqCst);
                let request = provider::stream(
                    profile,
                    messages.clone(),
                    clients.snapshot.definitions.clone(),
                    Arc::clone(&run.cancel),
                    |mut event, raw| {
                        if event["type"] == "provider_request" {event["toolsetId"]=json!(clients.snapshot.id);}
                        if event["type"] == "usage" {
                            *lock(&usage_seen_request) = event["usage"].clone();
                        }
                        if event["type"] == "text_delta" {
                            streamed_request.store(true, Ordering::SeqCst);
                            event["messageId"] = json!(message_id);
                        }
                        emit(event, raw)
                    },
                );
                let attempted=tokio::select!{r=request=>r,_=self.mcp.invalidated(&clients,&turn.roots)=>return Err("Native MCP config/authorization changed during provider request".into()),_=run.given_way()=>return Ok(())};
                let Err(error) = &attempted else {
                    recovery.completed();
                    break attempted;
                };
                if turn_recovery::goal_waits(journal, run) {
                    break attempted;
                }
                match recovery.next(error) {
                    turn_recovery::Next::Refused => break attempted,
                    turn_recovery::Next::Exhausted(kind, attempts) => {
                        recovery.stopped(kind, attempts, error, run)?;
                        break attempted;
                    }
                    turn_recovery::Next::Retry(retry) => {
                        let invalidated = self.mcp.invalidated(&clients, &turn.roots);
                        recovery
                            .wait(&retry, error, Some(&message_id), "chat", run, invalidated)
                            .await?;
                        if let Some(group)=run.group(){group.safe()?;}
                        if let Some((group,child))=&run.child {
                            group.safe()?;
                            group.reserve_request(child,provider::context_bytes(&messages,&clients.snapshot.definitions))?;
                        }
                    }
                }
            };
            let message = match attempted {
                Ok(message) => message,
                Err(error) => {
                    budget.learn_error(&error);
                    // A summary without a user request only answers the provider's own context-window refusal.
                    let eligible = !compacted
                        && run.child.is_none()
                        && provider::context_overflow(&error)
                        && !streamed.load(Ordering::SeqCst)
                        && run.group().is_none_or(|group| {
                            matches!(
                                group.snapshot()["status"].as_str(),
                                Some("completed" | "failed" | "cancelled")
                            )
                        });
                    if !eligible {
                        return Err(provider::with_image_hint(error, carries_image));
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
                        let invalidated = self.mcp.invalidated(&clients, &turn.roots);
                        recovery
                            .wait(&retry, failure, None, "compaction", run, invalidated)
                            .await?;
                        compaction = self
                            .compaction
                            .automatic(self, journal, run.cancel.clone(), profile, "automatic")
                            .await;
                    }
                    match compaction {
                        Ok(()) => {
                            recovery.completed();
                            compacted = true;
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
                            return Err(format!(
                                "{error} Automatic context compaction did not complete: {compaction}"
                            ))
                        }
                    }
                }
            };
            let usage = lock(&usage_seen).clone();
            if let Some(prompt) = usage["prompt_tokens"].as_i64() {
                budget.input_tokens = prompt.max(0);
                budget.output_tokens = usage["completion_tokens"].as_i64().unwrap_or(0).max(0);
                budget.has_usage = true;
                self.sessions.broadcast_to_session(
                    &turn.session_id,
                    MessageType::CONTEXT_BUDGET,
                    budget.view().to_payload(),
                    None,
                );
                lock(&self.budgets).insert(
                    turn.session_id.clone(),
                    (budget_key.clone(), budget.clone()),
                );
            }
            let truncated = message["__nativeTruncated"] == true;
            let mut message = message;
            if let Some(object) = message.as_object_mut() {
                object.remove("__nativeTruncated");
            }
            emit(
                json!({"type":"assistant_message","messageId":message_id,"text":message["content"]}),
                None,
            )?;
            emit(json!({"type":"provider_message","message":message}), None)?;
            if truncated {
                if let Some(calls) = message["tool_calls"].as_array().filter(|c| !c.is_empty()) {
                    for call in calls {
                        let id = call["id"].as_str().unwrap_or("truncated");
                        let name = call["function"]["name"].as_str().unwrap_or("unknown");
                        if !seen.insert(id.to_owned()) {
                            return Err("Provider repeated a tool call ID; execution stopped.".into());
                        }
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":"The provider response was cut off by its output limit. This call was not executed; retry it with smaller arguments or split the change."},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                    }
                    if run.cancel.load(Ordering::SeqCst){return Err("Cancelled".into());}
                    continue;
                }
                // Asked to go on in smaller steps, as on the CLI. The attempts are bounded and each
                // one is a request of this turn's budget.
                if request_index + 1 < request_budget {
                    if let Some(attempt) = recovery.output_attempt() {
                        emit(
                            json!({"type":"auto_continue","messageId":uuid::Uuid::new_v4().to_string(),"content":OUTPUT_CONTINUE_PROMPT,"reason":"output","attempt":attempt,"maxAttempts":MAX_OUTPUT_ATTEMPTS}),
                            None,
                        )?;
                        continue;
                    }
                }
                emit(
                    json!({"type":"response_truncated","messageId":message_id,"message":"The provider response was cut off by its output limit. Send a message to continue; the partial text above is not a completed answer."}),
                    None,
                )?;
                return Ok(());
            }
            recovery.output_completed();
            let Some(calls) = message["tool_calls"].as_array().filter(|c| !c.is_empty()) else {
                if let Some(group)=run.group(){
                    let undelivered=group.undelivered();
                    if !undelivered.is_empty(){
                        let results=group.join(&undelivered,true).await?;
                        group.safe()?;
                        group.deliver(results,"automatic")?;
                        if request_index+1==request_budget{break;}
                        continue;
                    }
                }
                // `Stop` runs when the turn is about to end, root-only. A block is one more step
                // until eight have been spent in this turn; each extra step counts against the
                // same request budget.
                if run.child.is_none() {
                    let blocked = self
                        .hook_stop(&hook_context, stop_blocks > 0)
                        .await;
                    cancelled(run)?;
                    if let Some(reason) = blocked {
                        // The hook always runs: a ninth block is what ends the turn, not the
                        // counter reaching eight.
                        if stop_blocks >= hooks::apply::MAX_STOP_BLOCKS {
                            emit(
                                json!({"type":"hook_notice","message":"A Stop hook asked the agent to continue after 8 Stop blocks in this turn; the turn ended."}),
                                None,
                            )?;
                            return Ok(());
                        }
                        if request_index + 1 == request_budget {
                            break;
                        }
                        stop_blocks += 1;
                        self.emit_hook_context(&hook_context, "Stop", &reason)?;
                        continue;
                    }
                }
                return Ok(());
            };
            for call in calls {
                let id = call["id"].as_str().unwrap();
                let name = call["function"]["name"].as_str().unwrap();
                if !seen.insert(id.to_owned()) {
                    return Err("Provider repeated a tool call ID; execution stopped.".into());
                }
                let raw_args = call["function"]["arguments"].as_str().unwrap_or("");
                let args: Value = match serde_json::from_str(raw_args) {
                    Ok(args) => args,
                    Err(_) => {
                        invalid_calls += 1;
                        let preview = raw_args.chars().take(200).collect::<String>();
                        emit(
                            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":format!("Tool arguments were not valid JSON: {preview}. Resend this call with complete JSON arguments.")},"isError":true,"outcome":"not_started"}),
                            None,
                        )?;
                        if invalid_calls > 3 {
                            return Err("The model produced four consecutive invalid tool calls; execution stopped.".into());
                        }
                        continue;
                    }
                };
                if !clients.snapshot.definitions.iter().any(|d|d["function"]["name"]==name) {
                    invalid_calls += 1;
                    emit(
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":format!("Tool '{name}' is not available in this request snapshot. Use one of the provided tools.")},"isError":true,"outcome":"not_started"}),
                        None,
                    )?;
                    if invalid_calls > 3 {
                        return Err("The model produced four consecutive invalid tool calls; execution stopped.".into());
                    }
                    continue;
                }
                if name == "update_plan" {
                    if let Some((group, child)) = &run.child {
                        group.reserve_tool(child)?;
                    }
                    match plan_steps(&args) {
                        Ok(steps) => {
                            invalid_calls = 0;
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
                            invalid_calls += 1;
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                                None,
                            )?;
                            if invalid_calls > 3 {
                                return Err("The model produced four consecutive invalid tool calls; execution stopped.".into());
                            }
                        }
                    }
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
                invalid_calls = 0;
                if let Some((group,child))=&run.child{group.reserve_tool(child)?;}
                if let Some((_,child))=&run.child {
                    let baseline=lock(&child.baseline_sha256).clone().ok_or("Child prepared baseline is missing")?;
                    if self.worktrees.verify_live_prepared(&child.worktree,&baseline)? != turn.roots[0] {
                        return Err("Child worktree identity changed before tool preparation".into());
                    }
                }
                emit(
                    json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                    None,
                )?;
                let mut context = ToolContext {
                    roots: turn.roots.clone(),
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
                    touched_dirs: Arc::clone(&run.touched_dirs),
                    checkpoint: None,
                    processes: Some(Arc::clone(&self.processes)),
                    web_search: self.web_search.search(),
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
                };
                if matches!(name,"delegate_task"|"wait_for_tasks"|"cancel_task") {
                    if run.child.is_some(){return Err("Children cannot delegate".into());}
                    let existing=run.group();
                    let validation=match name {
                        "delegate_task"=>delegation::validate_launch(&args,run.requests.load(Ordering::SeqCst)),
                        "wait_for_tasks"=>delegation::parse_wait(&args).map(|_|()),
                        _=>delegation::parse_cancel(&args).map(|_|())
                    }.and_then(|_|if name!="delegate_task"&&existing.is_none(){Err("No accepted native task group exists in this root run".into())}else{Ok(())});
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
                    let control=async {
                        match name {
                            "delegate_task"=>group.launch(&args,id,run.requests.load(Ordering::SeqCst)),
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
                    if name!="delegate_task"&&!is_error{group.deliver(value.as_array().unwrap().clone(),"tool")?;}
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
                    self.mcp_resource_call(&mut clients, run, journal, &context, &args)
                        .await?;
                    self.hook_after_mcp(&hook_context, name, &args, id).await;
                    continue;
                }
                if clients.snapshot.routes.contains_key(name) {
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
                    self.mcp_call(&mut clients,run,journal,&context,name,&args).await?;
                    self.hook_after_mcp(&hook_context, name, &args, id).await;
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
                    delegation::parse_apply(&args).and_then(|task| {
                        match self.prepare_task_apply(
                            &turn.working_dir,
                            &turn.session_id,
                            &task,
                            &turn.roots,
                        )? {
                            Some(apply) => executor.prepared_task_apply(&context, apply),
                            None => Ok(PreparedTool::ReadOnly(
                                json!({"status":"no_changes","taskId":task}),
                            )),
                        }
                    })
                } else {
                    executor.prepare(&context, name, &args).await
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
                        let mut preview = action.summary();
                        if let Some((_,child))=&run.child {
                            preview["workspace"]["worktreeId"] = json!(child.worktree.worktree_id);
                            preview["workspace"]["sourceCwd"] = json!(child.worktree.source_cwd);
                        }
                        if !rules_truncated {
                            if let Some(target) = preview["path"].as_str().or_else(|| preview["cwd"].as_str()) {
                                if let Some(missing) = prompt::missing_rule(
                                    &turn.roots,
                                    std::path::Path::new(target),
                                    &delivered_rules,
                                ) {
                                    tools::paths::record_touched(
                                        &context,
                                        &turn.roots,
                                        std::path::Path::new(target),
                                    );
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
                        // A search grant belongs to one provider: switching provider asks again.
                        let search_key = (name == "web_search")
                            .then(|| preview["providerId"].as_str().unwrap_or("").to_owned());
                        let grant = match name {
                            "edit_file" | "write_file" | "apply_task_result" => {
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
                        let git_metadata = preview["path"].as_str().is_some_and(|path| {
                            path.split(['/', '\\'])
                                .any(|part| part.eq_ignore_ascii_case(".git"))
                        });
                        let hardlinked = preview["hardlinked"] == true
                            || preview["path"].as_str().is_some_and(has_multiple_links);
                        let is_command =
                            matches!(name, "run_command" | "start_process");
                        // A prefix rule answers a bounded command the user was shown. A background
                        // process keeps running after the turn, which is a different consent, so a
                        // rule never covers `start_process` and its card never creates one.
                        let rule_tool = name == "run_command";
                        let session_granted = grant.as_ref().is_some_and(|kind| {
                            self.granted(&turn.session_id, kind, &turn.roots)
                        });
                        let mut allowed_by_rule: Option<String> = None;
                        // Hooks can only tighten: a hook's `ask` forces the card below even when a
                        // session grant or a prefix rule would have skipped it.
                        let mut automatic = !context.force_card
                            && policy::may_skip_approval(session_granted, git_metadata, hardlinked);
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
                        let request = uuid::Uuid::new_v4().to_string();
                        let mut remember_session = false;
                        let mut chosen_rule = None;
                        let mut network = false;
                        let approved = if automatic {
                            let mut granted = json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":name,"preview":preview,"scope":"session"});
                            if let Some(rule) = &allowed_by_rule {
                                granted["scope"] = json!("rule");
                                granted["rule"] = json!(rule);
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
                            *lock(&run.pending) = Some(Pending {
                                request: request.clone(),
                                call: id.into(),
                                sender: tx,
                                command,
                            });
                            emit(
                                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":name,"arguments":args,"preview":preview}),
                                None,
                            )?;
                            let decision = tokio::select! {_ = provider::cancelled(&run.cancel)=>None,decision=rx=>decision.ok()};
                            lock(&run.pending).take();
                            let approved = decision.as_ref().is_some_and(|answer| answer.approved);
                            remember_session = decision
                                .as_ref()
                                .is_some_and(|answer| answer.session && answer.approved);
                            network = approved
                                && cfg!(windows)
                                && is_command
                                && decision.as_ref().is_some_and(|answer| answer.network);
                            if let Some(answer) = decision {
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
                            let effect_roots=run.child.as_ref().map(|(_,child)|lock(&child.effect_roots).clone()).unwrap_or_else(||turn.roots.clone());
                            effect_lease=Some(self.effects.acquire(&effect_roots,&run.cancel).await?);
                            if let Some((group,child))=&run.child{group.safe()?;group.status(child,"running")?;}
                            if let Some(group)=run.group(){group.safe()?;}
                            context.plan_mode = run.plan_mode();
                            if (context.plan_mode && !action.allowed_in_plan_mode()) || run.cancel.load(Ordering::SeqCst) || tools::paths::canonical_roots(&turn.roots)?!=turn.roots {return Err("Approved action became stale".into());}
                            if let Some((_,child))=&run.child {
                                let baseline=lock(&child.baseline_sha256).clone().ok_or("Child prepared baseline is missing")?;
                                if self.worktrees.verify_live_prepared(&child.worktree,&baseline)? != turn.roots[0] {return Err("Approved child worktree changed".into());}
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
                            executor.execute(&context, *action).await
                        } else {
                            Err("The user declined this tool action.".into())
                        }
                    }
                    Err(error) => Err(error),
                };
                let result = match result {
                    Ok(mut value)
                        if run.group().is_none()
                            && matches!(
                                value["termination"].as_str(),
                                Some("timed_out" | "output_limit")
                            ) =>
                    {
                        value["inspectionRequired"] = json!(true);
                        value["notice"] = json!("The command was stopped after a timeout or output limit. Partial local effects may exist; inspect the files and the complete saved output before retrying. Do not repeat the same command unchanged.");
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
                    event["outcome"] = json!("terminated");
                }
                emit(event, None)?;
                self.hook_post_tool(&hook_context, name, &args, id, &response)
                    .await;
                cancelled(run)?;
                drop(effect_lease);
                if run.cancel.load(Ordering::SeqCst){return Err("Cancelled".into());}
            }
        }
        run.budget_exhausted.store(true, Ordering::SeqCst);
        self.emit(
            journal,
            &run.id,
            json!({"type":"turn_budget_exhausted","message":"The turn reached its model-request budget. Send a message to continue; nothing was replayed."}),
            None,
        )?;
        Ok(())
        }.await;
        #[cfg(test)]
        {
            let hook = lock(&self.before_native_cleanup).remove(&turn.session_id);
            if let Some((entered, release)) = hook {
                let _ = entered.send(());
                let _ = release.await;
            }
        }
        clients.close().await;
        result
    }
}

#[cfg(test)]
mod grant_tests {
    use super::*;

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
