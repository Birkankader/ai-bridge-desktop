//! Cooperative exclusion for native effects in overlapping canonical roots. A lease holds some roots
//! alone and others shared: two shared leases on one root go together, and anything held alone
//! waits for every other lease on that root. Requests that conflict are served in the order they
//! came, so a write is not starved by a stream of commands.
use super::{lock, provider};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc, Mutex},
};
fn lease_path(path: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        let text = resolved.to_string_lossy();
        let local = text.strip_prefix(r"\\?\").unwrap_or(&text);
        PathBuf::from(local.to_lowercase())
    }
    #[cfg(not(windows))]
    {
        resolved
    }
}
fn overlaps(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.iter()
        .any(|a| b.iter().any(|b| a.starts_with(b) || b.starts_with(a)))
}
/// What one lease holds: roots alone, and roots it shares with other shared leases.
#[derive(Clone)]
struct Scope {
    id: String,
    exclusive: Vec<PathBuf>,
    shared: Vec<PathBuf>,
}
impl Scope {
    fn conflicts(&self, other: &Scope) -> bool {
        overlaps(&self.exclusive, &other.exclusive)
            || overlaps(&self.exclusive, &other.shared)
            || overlaps(&self.shared, &other.exclusive)
    }
}
#[derive(Default)]
struct Held {
    leases: Vec<Scope>,
    /// Requests not served yet, oldest first.
    waiting: Vec<Scope>,
}
#[derive(Default)]
pub struct Effects {
    held: Mutex<Held>,
    changed: tokio::sync::Notify,
}
pub struct Lease {
    owner: Arc<Effects>,
    id: String,
}
impl Drop for Lease {
    fn drop(&mut self) {
        lock(&self.owner.held)
            .leases
            .retain(|scope| scope.id != self.id);
        self.owner.changed.notify_waiters();
    }
}
/// A request in line; leaving the line, served or not, lets the ones behind it look again.
struct InLine {
    owner: Arc<Effects>,
    id: String,
}
impl Drop for InLine {
    fn drop(&mut self) {
        lock(&self.owner.held)
            .waiting
            .retain(|scope| scope.id != self.id);
        self.owner.changed.notify_waiters();
    }
}
/// What an action of a delegated child can touch, which decides how its roots are held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildEffect {
    /// A file tool: it writes only in the child's own worktree.
    Edit,
    /// A command, a background process or an MCP call. It runs in the worktree, but it may read the
    /// source project and Git while a sibling's command does.
    Command,
    /// A Git write, or preparing or capturing a worktree: the repository's Git metadata alone.
    Git,
}
/// The roots an action of a child holds alone and shared, from the child's `[source, worktree,
/// Git metadata]` roots. Any other set, such as a read-only child's own folders, is held alone.
pub fn child_scope(roots: &[PathBuf], effect: ChildEffect) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let [source, tree, git] = roots else {
        return (roots.to_vec(), Vec::new());
    };
    let (source, tree, git) = (source.clone(), tree.clone(), git.clone());
    match effect {
        ChildEffect::Edit => (vec![tree], Vec::new()),
        ChildEffect::Command => (vec![tree], vec![source, git]),
        ChildEffect::Git => (vec![tree, git], vec![source]),
    }
}
impl Effects {
    /// Holds `exclusive` alone and `shared` with other shared leases, once nothing that conflicts
    /// is held or waiting ahead of this request.
    pub async fn acquire(
        self: &Arc<Self>,
        exclusive: &[PathBuf],
        shared: &[PathBuf],
        cancel: &AtomicBool,
    ) -> Result<Lease, String> {
        let scope = Scope {
            id: uuid::Uuid::new_v4().to_string(),
            exclusive: exclusive.iter().map(|root| lease_path(root)).collect(),
            shared: shared.iter().map(|root| lease_path(root)).collect(),
        };
        lock(&self.held).waiting.push(scope.clone());
        let _in_line = InLine {
            owner: self.clone(),
            id: scope.id.clone(),
        };
        loop {
            let changed = self.changed.notified();
            {
                let mut held = lock(&self.held);
                let place = held
                    .waiting
                    .iter()
                    .position(|other| other.id == scope.id)
                    .unwrap_or(0);
                let blocked = held.leases.iter().any(|other| scope.conflicts(other))
                    || held.waiting[..place]
                        .iter()
                        .any(|other| scope.conflicts(other));
                if !blocked {
                    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                        return Err("Cancelled before workspace effect dispatch".into());
                    }
                    held.waiting.retain(|other| other.id != scope.id);
                    held.leases.push(scope.clone());
                    return Ok(Lease {
                        owner: self.clone(),
                        id: scope.id,
                    });
                }
            }
            tokio::select! {_=changed=>{},_=provider::cancelled(cancel)=>return Err("Cancelled waiting for workspace".into())}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn native_effect_lease_excludes_overlapping_roots_and_cancels_waiters() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let roots = super::super::tools::paths::canonical_roots(&[root.path().into()]).unwrap();
        let nested = super::super::tools::paths::canonical_roots(&[nested]).unwrap();
        let owner = Arc::new(Effects::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let lease = owner.acquire(&roots, &[], &cancel).await.unwrap();
        let (started, pending) = tokio::sync::oneshot::channel();
        let waiter = {
            let owner = owner.clone();
            let cancel = cancel.clone();
            let roots = nested.clone();
            tokio::spawn(async move {
                let _ = started.send(());
                owner.acquire(&roots, &[], &cancel).await
            })
        };
        pending.await.unwrap();
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(waiter.await.unwrap().is_err());
        drop(lease);
        assert!(owner
            .acquire(&nested, &[], &AtomicBool::new(false))
            .await
            .is_ok());
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn native_effect_lease_matches_verbatim_and_normal_windows_roots() {
        let root = tempfile::tempdir().unwrap();
        let ordinary = super::super::tools::paths::canonical_roots(&[root.path().into()]).unwrap();
        let verbatim = PathBuf::from(format!(r"\\?\{}", ordinary[0].display()));
        let effects = Arc::new(Effects::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let held = effects.acquire(&ordinary, &[], &cancel).await.unwrap();
        let waiting = {
            let effects = effects.clone();
            let cancel = cancel.clone();
            tokio::spawn(async move { effects.acquire(&[verbatim], &[], &cancel).await })
        };
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(waiting.await.unwrap().is_err());
        drop(held);
    }
    /// Whether `acquire` is still waiting after the runtime had a chance to serve it.
    async fn waits(task: &tokio::task::JoinHandle<Result<Lease, String>>) -> bool {
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        !task.is_finished()
    }
    fn request(
        owner: &Arc<Effects>,
        exclusive: Vec<PathBuf>,
        shared: Vec<PathBuf>,
    ) -> tokio::task::JoinHandle<Result<Lease, String>> {
        let owner = owner.clone();
        tokio::spawn(async move {
            owner
                .acquire(&exclusive, &shared, &AtomicBool::new(false))
                .await
        })
    }
    // 3a: shared leases go together, a lease alone waits for them, and a shared request that came
    // after it waits behind it instead of starving it.
    #[tokio::test]
    async fn shared_leases_go_together_and_a_waiting_write_is_served_first() {
        let root = tempfile::tempdir().unwrap();
        let roots = super::super::tools::paths::canonical_roots(&[root.path().into()]).unwrap();
        let owner = Arc::new(Effects::default());
        let none = AtomicBool::new(false);
        let first = owner.acquire(&[], &roots, &none).await.unwrap();
        let second = owner.acquire(&[], &roots, &none).await.unwrap();
        let write = request(&owner, roots.clone(), vec![]);
        assert!(waits(&write).await);
        let late = request(&owner, vec![], roots.clone());
        assert!(
            waits(&late).await,
            "a later reader waits behind the waiting write"
        );
        drop(first);
        assert!(waits(&write).await);
        drop(second);
        let write = write.await.unwrap().unwrap();
        assert!(waits(&late).await);
        drop(write);
        assert!(late.await.unwrap().is_ok());
    }
    // 3a, the lock table: children's commands and edits go side by side in their own worktrees,
    // Git writes and the root's own actions still wait.
    #[tokio::test]
    async fn children_work_side_by_side_and_git_and_the_source_stay_alone() {
        let source = tempfile::tempdir().unwrap();
        std::fs::create_dir(source.path().join(".git")).unwrap();
        let data = tempfile::tempdir().unwrap();
        for name in ["alpha", "beta"] {
            std::fs::create_dir(data.path().join(name)).unwrap();
        }
        let roots = |tree: &str| {
            super::super::tools::paths::canonical_roots(&[
                source.path().into(),
                data.path().join(tree),
                source.path().join(".git"),
            ])
            .unwrap()
        };
        let (alpha, beta) = (roots("alpha"), roots("beta"));
        let owner = Arc::new(Effects::default());
        let none = AtomicBool::new(false);
        let scope = |roots: &[PathBuf], effect| child_scope(roots, effect);
        let (exclusive, shared) = scope(&alpha, ChildEffect::Command);
        let command = owner.acquire(&exclusive, &shared, &none).await.unwrap();
        // Beta edits and runs a command while Alpha's command runs.
        let (exclusive, shared) = scope(&beta, ChildEffect::Edit);
        drop(owner.acquire(&exclusive, &shared, &none).await.unwrap());
        let (exclusive, shared) = scope(&beta, ChildEffect::Command);
        drop(owner.acquire(&exclusive, &shared, &none).await.unwrap());
        // Alpha's own edit waits for its command: one worktree, one action.
        let (exclusive, shared) = scope(&alpha, ChildEffect::Edit);
        let own_edit = request(&owner, exclusive, shared);
        assert!(waits(&own_edit).await);
        // A Git write and the root's action on the source wait for the command.
        let (exclusive, shared) = scope(&beta, ChildEffect::Git);
        let git = request(&owner, exclusive, shared);
        assert!(waits(&git).await);
        let source_roots =
            super::super::tools::paths::canonical_roots(&[source.path().into()]).unwrap();
        let apply = request(&owner, source_roots.clone(), vec![]);
        assert!(waits(&apply).await);
        drop(command);
        drop(own_edit.await.unwrap().unwrap());
        let git = git.await.unwrap().unwrap();
        assert!(
            waits(&apply).await,
            "the root waits for the Git write ahead of it"
        );
        drop(git);
        let apply = apply.await.unwrap().unwrap();
        // Two actions on the source never overlap.
        let second = request(&owner, source_roots, vec![]);
        assert!(waits(&second).await);
        drop(apply);
        assert!(second.await.unwrap().is_ok());
        // A set that is not a worktree's is held alone, as before.
        let read_only = super::super::tools::paths::canonical_roots(&[data.path().into()]).unwrap();
        assert_eq!(
            child_scope(&read_only, ChildEffect::Command),
            (read_only.clone(), Vec::new())
        );
    }
}
