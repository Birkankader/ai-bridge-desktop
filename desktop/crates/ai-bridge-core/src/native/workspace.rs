//! Cooperative exclusion for native effects in overlapping canonical roots.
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
#[derive(Default)]
pub struct Effects {
    held: Mutex<Vec<(String, Vec<PathBuf>)>>,
    changed: tokio::sync::Notify,
}
pub struct Lease {
    owner: Arc<Effects>,
    id: String,
}
impl Drop for Lease {
    fn drop(&mut self) {
        lock(&self.owner.held).retain(|(id, _)| id != &self.id);
        self.owner.changed.notify_waiters();
    }
}
impl Effects {
    pub async fn acquire(
        self: &Arc<Self>,
        roots: &[PathBuf],
        cancel: &AtomicBool,
    ) -> Result<Lease, String> {
        let roots = roots
            .iter()
            .map(|root| lease_path(root))
            .collect::<Vec<_>>();
        loop {
            let changed = self.changed.notified();
            {
                let mut held = lock(&self.held);
                if !held.iter().any(|(_, other)| {
                    roots
                        .iter()
                        .any(|a| other.iter().any(|b| a.starts_with(b) || b.starts_with(a)))
                }) {
                    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                        return Err("Cancelled before workspace effect dispatch".into());
                    }
                    let id = uuid::Uuid::new_v4().to_string();
                    held.push((id.clone(), roots.clone()));
                    return Ok(Lease {
                        owner: self.clone(),
                        id,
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
        let lease = owner.acquire(&roots, &cancel).await.unwrap();
        let (started, pending) = tokio::sync::oneshot::channel();
        let waiter = {
            let owner = owner.clone();
            let cancel = cancel.clone();
            let roots = nested.clone();
            tokio::spawn(async move {
                let _ = started.send(());
                owner.acquire(&roots, &cancel).await
            })
        };
        pending.await.unwrap();
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(waiter.await.unwrap().is_err());
        drop(lease);
        assert!(owner
            .acquire(&nested, &AtomicBool::new(false))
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
        let held = effects.acquire(&ordinary, &cancel).await.unwrap();
        let waiting = {
            let effects = effects.clone();
            let cancel = cancel.clone();
            tokio::spawn(async move { effects.acquire(&[verbatim], &cancel).await })
        };
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(waiting.await.unwrap().is_err());
        drop(held);
    }
}
