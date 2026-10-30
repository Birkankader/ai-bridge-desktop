//! AI Bridge's in-process model/tool loop. External agent adapters remain independent.
pub mod checkpoints;
pub mod compaction;
pub mod config;
pub mod delegation;
mod fork;
#[cfg(test)]
mod integration_tests;
#[cfg(test)]
mod live_eval_tests;
pub mod mcp;
pub mod prompt;
pub mod provider;
pub mod store;
pub mod tools;
mod workspace;
pub mod worktrees;
use crate::{
    protocol::MessageType,
    sessions::{LiveProcess, LiveSessions},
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
use tools::{PreparedTool, ToolContext, ToolExecutor};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
struct Pending {
    request: String,
    call: String,
    sender: oneshot::Sender<Decision>,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Decision {
    pub approved: bool,
    pub session: bool,
}
#[derive(Default)]
struct SessionGrants {
    roots: Vec<PathBuf>,
    edits: bool,
    mcp: HashSet<String>,
    commands: HashSet<String>,
}
pub(crate) enum GrantKind<'a> {
    Edits,
    Mcp(&'a str),
    Command(&'a str),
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
        }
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
}
impl Run {
    fn cancel_execution(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.limiter.mark_stopping(&self.task_id);
    }
    fn group(&self) -> Option<Arc<delegation::Group>> {
        lock(&self.group).clone()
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

fn save_attachments(
    journal: &Mutex<store::Journal>,
    attachments: &[Value],
) -> Result<Vec<Value>, String> {
    if attachments.is_empty() {
        return Ok(vec![]);
    }
    if attachments.len() > MAX_IMAGES {
        return Err(format!(
            "At most {MAX_IMAGES} image attachments are allowed."
        ));
    }
    let dir = lock(journal).dir.clone().join("images");
    std::fs::create_dir_all(&dir).map_err(|_| "Image attachment storage is unavailable.")?;
    let mut saved = Vec::with_capacity(attachments.len());
    let mut total_bytes = 0usize;
    for attachment in attachments {
        if attachment["type"] != "image" {
            return Err("Only image attachments are supported.".into());
        }
        let mime = attachment["mimeType"]
            .as_str()
            .filter(|mime| {
                matches!(
                    *mime,
                    "image/png" | "image/jpeg" | "image/gif" | "image/webp"
                )
            })
            .ok_or("Unsupported image attachment type.")?;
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
            "image/png" => bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
            "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
            "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
            _ => bytes.starts_with(b"RIFF") && bytes.len() >= 12 && &bytes[8..12] == b"WEBP",
        };
        if !magic {
            return Err("The image attachment content does not match its MIME type.".into());
        }
        total_bytes = total_bytes.saturating_add(bytes.len());
        if total_bytes > 20 * 1024 * 1024 {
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
        let path = dir.join(&file_name);
        let valid_existing = std::fs::symlink_metadata(&path)
            .ok()
            .filter(|metadata| metadata.file_type().is_file())
            .and_then(|_| std::fs::read(&path).ok())
            .is_some_and(|existing| existing == bytes);
        if !valid_existing {
            if path.exists() {
                std::fs::remove_file(&path)
                    .map_err(|_| "Image attachment could not be replaced.")?;
            }
            let temporary = dir.join(format!(".{hash}.{extension}.{}.tmp", uuid::Uuid::new_v4()));
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options
                .open(&temporary)
                .map_err(|_| "Image attachment could not be stored.")?;
            std::io::Write::write_all(&mut file, &bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| "Image attachment could not be stored.")?;
            if std::fs::rename(&temporary, &path).is_err() {
                let _ = std::fs::remove_file(&temporary);
                return Err("Image attachment could not be stored.".into());
            }
        }
        saved.push(json!({
            "type":"image",
            "fileName":attachment["fileName"].as_str().unwrap_or("image"),
            "mimeType":mime,
            "path":format!("images/{file_name}"),
            "sha256":hash,
            "bytes":bytes.len(),
        }));
    }
    Ok(saved)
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
    pub(crate) admission: Mutex<()>,
    grants: Mutex<HashMap<String, SessionGrants>>,
    budgets: Mutex<HashMap<String, (String, crate::chat::context_budget::ContextBudget)>>,
    data_dir: PathBuf,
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
}
impl NativeRuntime {
    pub fn new(paths: &Paths, sessions: Arc<LiveSessions>, tasks: Arc<RuntimeTasks>) -> Arc<Self> {
        Arc::new(Self {
            config: config::ProviderConfig::new(paths),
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
            admission: Mutex::default(),
            grants: Mutex::default(),
            budgets: Mutex::default(),
            data_dir: paths.data_dir().to_path_buf(),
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
    /// Read-only inventory of retained task packages; no chat, journal or source is inspected.
    pub fn retention(&self) -> Result<Value, String> {
        self.worktrees.retention()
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
    pub fn stop(&self, id: &str) -> bool {
        if self.compaction.stop(self, id) {
            return true;
        }
        if let Some(r) = lock(&self.runs).get(id) {
            r.interrupt();
            true
        } else {
            false
        }
    }
    pub fn stop_all(&self) {
        self.mcp.stop_all();
        self.compaction.stop_all(self);
        for r in lock(&self.runs).values() {
            r.interrupt();
        }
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
            run,
            request,
            call,
            Decision { approved, session },
            false,
        )
    }
    fn answer_inner(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        decision: Decision,
        child_allowed: bool,
    ) -> Result<(), String> {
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
        if !pending
            .as_ref()
            .is_some_and(|p| p.request == request && p.call == call)
        {
            return Err("This native permission request is stale.".into());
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
                matches!(name, "edit_file" | "write_file" | "run_command")
                    || name.starts_with("mcp_")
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
                None => Arc::new(self.config.load()?),
            };
            if !turn.attachments.is_empty() && profile.public["imageInput"] != true {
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
        let saved_attachments = save_attachments(journal, &turn.attachments)?;
        emit(
            json!({"type":"turn_started","messageId":turn.message_id,"content":turn.content,"attachments":saved_attachments}),
            None,
        )?;
        if run.child.is_none() {
            self.recover_native_results(&turn.working_dir, &turn.session_id, &run.id, journal)?;
        }
        let turn_seq = lock(journal).records.last().unwrap()["seq"]
            .as_u64()
            .unwrap();
        let plan_mode = run.plan_mode();
        let prepared_prompt =
            prompt::build(&turn.roots, profile.public["model"].as_str().unwrap_or(""));
        emit(
            json!({"type":"prompt_context","rules":prepared_prompt.rules,"skipped":prepared_prompt.skipped}),
            None,
        )?;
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
                plan_mode,
                run.cancel.clone(),
                Some(&sampling),
                &mut |event| emit(event, None),
            )
            .await?;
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
            32
        } else {
            profile.public["requestBudget"]
                .as_u64()
                .unwrap_or(100)
                .clamp(1, 300) as usize
        };
        let mut invalid_calls = 0u32;
        for request_index in 0..request_budget {
            run.requests.store(request_index as u64+1,Ordering::SeqCst);
            if let Some(group)=run.group(){group.safe()?;}
            if let Some((group,_))=&run.child{group.safe()?;}
            if run.cancel.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            self.mcp.valid_turn(&clients,&turn.roots)?;
            let message_id = uuid::Uuid::new_v4().to_string();
            let mut messages = {
                let journal = lock(journal);
                if profile.public["imageInput"] == true {
                    store::messages_in(&journal)?
                } else {
                    store::messages(&journal.records)?
                }
            };
            let mut extra = prepared_prompt
                .messages
                .iter()
                .skip(1)
                .cloned()
                .collect::<Vec<_>>();
            extra.push(prompt::mode_message(if run.plan_mode() {
                "plan"
            } else {
                "ask_before_edit"
            }));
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
            let streamed = Arc::new(AtomicBool::new(false));
            let streamed_request = streamed.clone();
            let usage_seen = Arc::new(Mutex::new(Value::Null));
            let usage_seen_request = usage_seen.clone();
            let request = provider::stream(
                profile,
                messages,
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
            let attempted=tokio::select!{r=request=>r,_=self.mcp.invalidated(&clients,&turn.roots)=>return Err("Native MCP config/authorization changed during provider request".into())};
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
                        return Err(error);
                    }
                    match self
                        .compaction
                        .automatic(self, journal, run.cancel.clone(), profile, "automatic")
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
                emit(
                    json!({"type":"response_truncated","messageId":message_id,"message":"The provider response was cut off by its output limit. Send a message to continue; the partial text above is not a completed answer."}),
                    None,
                )?;
                return Ok(());
            }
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
                            emit(
                                json!({"type":"tool_call","toolCallId":id,"name":name,"arguments":args}),
                                None,
                            )?;
                            emit(json!({"type":"plan_updated","steps":steps}), None)?;
                            emit(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"status":"ok","steps":steps},"isError":false}),
                                None,
                            )?;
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
                    checkpoint: None,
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
                    emit(json!({"type":"tool_result","toolCallId":id,"name":name,"content":value,"isError":is_error}),None)?;
                    if name!="delegate_task"&&!is_error{group.deliver(value.as_array().unwrap().clone(),"tool")?;}
                    continue;
                }
                if name == "list_mcp_resources" {
                    let valid = args.as_object().is_some_and(|object| object.is_empty());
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
                        json!({"type":"tool_result","toolCallId":id,"name":name,"content":content,"isError":is_error}),
                        None,
                    )?;
                    continue;
                }
                if name == "read_mcp_resource" {
                    self.mcp_resource_call(&mut clients, run, journal, &context, &args)
                        .await?;
                    continue;
                }
                if clients.snapshot.routes.contains_key(name) {
                    self.mcp_call(&mut clients,run,journal,&context,name,&args).await?;
                    continue;
                }
                let mut effect_lease=None;
                let prepared = executor.prepare(&context, name, &args).await;
                let result = match prepared {
                    Ok(PreparedTool::ReadOnly(value)) => Ok(value),
                    Ok(PreparedTool::Action(action)) => {
                        let mut preview = action.summary();
                        if let Some((_,child))=&run.child {
                            preview["workspace"]["worktreeId"] = json!(child.worktree.worktree_id);
                            preview["workspace"]["sourceCwd"] = json!(child.worktree.source_cwd);
                        }
                        let command_key = if name == "run_command" {
                            Some(
                                json!([
                                    preview["shell"],
                                    preview["cwd"],
                                    preview["command"],
                                    preview["timeoutMs"]
                                ])
                                .to_string(),
                            )
                        } else {
                            None
                        };
                        let grant = match name {
                            "edit_file" | "write_file" => Some(GrantKind::Edits),
                            "run_command" => command_key.as_deref().map(GrantKind::Command),
                            _ => None,
                        };
                        let git_metadata = preview["path"].as_str().is_some_and(|path| {
                            path.split(['/', '\\'])
                                .any(|part| part.eq_ignore_ascii_case(".git"))
                        });
                        let hardlinked = preview["path"]
                            .as_str()
                            .is_some_and(has_multiple_links);
                        let automatic = !git_metadata
                            && !hardlinked
                            && grant
                                .as_ref()
                                .is_some_and(|kind| {
                                    self.granted(&turn.session_id, kind, &turn.roots)
                                });
                        let request = uuid::Uuid::new_v4().to_string();
                        let mut remember_session = false;
                        let approved = if automatic {
                            emit(
                                json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":name,"preview":preview,"scope":"session"}),
                                None,
                            )?;
                            true
                        } else {
                            let (tx, rx) = oneshot::channel();
                            *lock(&run.pending) = Some(Pending {
                                request: request.clone(),
                                call: id.into(),
                                sender: tx,
                            });
                            emit(
                                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":name,"arguments":args,"preview":preview}),
                                None,
                            )?;
                            let decision = tokio::select! {_ = provider::cancelled(&run.cancel)=>None,decision=rx=>decision.ok()};
                            lock(&run.pending).take();
                            let approved = decision.is_some_and(|decision| decision.approved);
                            remember_session = decision.is_some_and(|decision| decision.session && decision.approved);
                            emit(
                                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved,"cancelled":run.cancel.load(Ordering::SeqCst)}),
                                None,
                            )?;
                            approved
                        };
                        if remember_session {
                            if let Some(grant) = &grant {
                                self.remember(&turn.session_id, grant, &turn.roots);
                            }
                        }
                        if approved {
                            if let Some((group,child))=&run.child{group.status(child,"waiting_workspace")?;}
                            let effect_roots=run.child.as_ref().map(|(_,child)|lock(&child.effect_roots).clone()).unwrap_or_else(||turn.roots.clone());
                            effect_lease=Some(self.effects.acquire(&effect_roots,&run.cancel).await?);
                            if let Some((group,child))=&run.child{group.safe()?;group.status(child,"running")?;}
                            if let Some(group)=run.group(){group.safe()?;}
                            context.plan_mode = run.plan_mode();
                            if context.plan_mode || run.cancel.load(Ordering::SeqCst) || tools::paths::canonical_roots(&turn.roots)?!=turn.roots {return Err("Approved action became stale".into());}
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
                let mut event = json!({"type":"tool_result","toolCallId":id,"name":name,"content":value,"isError":is_error});
                if inspection {
                    event["outcome"] = json!("terminated");
                }
                emit(event, None)?;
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
