import { useCallback, useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type RetainedTaskPackage, type RetainedTasks } from '@/shared';
import { ConversationDialog } from '@/components/ConversationTools/ConversationDialog';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';

function size(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

/** Some handlers report refusal in an ACK; keep that distinct from a list. */
function checked<T>(response: T): T {
  const value = response as T & { status?: string; error?: string };
  if (value?.status === 'error') throw new Error(value.error || 'Retention request failed');
  return response;
}

/**
 * Explicit, previewable deletion of retained child worktree packages.
 *
 * Nothing here is automatic: the user selects exact packages, sees their total
 * size and saved-change state, and confirms a second time. Checkpoint blobs,
 * chats and the source project are outside this action.
 */
export function RetainedTasksDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation('settings');
  const { send } = useBridgeContext();
  const { confirm, confirmDialog } = useConfirmDialog();
  const [page, setPage] = useState<RetainedTasks | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const load = useCallback(async () => {
    try {
      const response = checked(await send<RetainedTasks>(MessageType.GET_NATIVE_RETENTION, {}));
      setPage(response);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);
  useEffect(() => {
    void load();
  }, [load]);

  const chosen = (page?.packages ?? []).filter((item) => selected.has(item.worktreeId));
  const chosenBytes = chosen.reduce((total, item) => total + item.bytes, 0);
  const toggle = (worktreeId: string) => {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(worktreeId)) next.delete(worktreeId);
      else next.add(worktreeId);
      return next;
    });
    setNotice('');
  };

  const remove = async () => {
    if (!chosen.length) return;
    const confirmed = await confirm({
      title: t('retention.confirmTitle'),
      message: t('retention.confirmBody', { count: chosen.length, size: size(chosenBytes) }),
      confirmLabel: t('retention.confirm'),
      variant: 'danger',
    });
    if (!confirmed) return;
    setBusy(true);
    setError('');
    setNotice('');
    let removed = 0;
    let failed = 0;
    for (const item of chosen) {
      try {
        checked(await send(MessageType.DELETE_NATIVE_RETENTION, { worktreeId: item.worktreeId }));
        removed += 1;
      } catch {
        failed += 1;
      }
    }
    setSelected(new Set());
    await load();
    setBusy(false);
    if (failed) setError(t('retention.deleteFailed', { count: failed }));
    else setNotice(t('retention.deleted', { count: removed }));
  };

  return (
    <ConversationDialog title={t('retention.title')} onClose={onClose}>
      <div className="space-y-3 overflow-auto p-4">
        <p className="text-sm text-text-secondary">{t('retention.explainer')}</p>
        {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
        {notice && <p role="status" className="text-sm text-text-secondary">{notice}</p>}
        {!page && !error && <p role="status" className="text-sm">{t('retention.loading')}</p>}
        {page?.packages.length === 0 && <p className="text-sm text-text-secondary">{t('retention.empty')}</p>}
        {page?.packages.map((item) => (
          <RetainedRow key={item.worktreeId} item={item} checked={selected.has(item.worktreeId)} disabled={busy} onToggle={() => toggle(item.worktreeId)} />
        ))}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border-default pt-3">
          <span className="text-xs text-text-secondary">{t('retention.selected', { count: chosen.length, size: size(chosenBytes) })}</span>
          <button
            type="button"
            disabled={!chosen.length || busy}
            onClick={() => void remove()}
            className="rounded-md bg-state-error-fg px-3 py-2 text-sm font-medium text-text-inverse disabled:opacity-50"
          >
            {busy ? t('retention.deleting') : t('retention.delete')}
          </button>
        </div>
      </div>
      {confirmDialog}
    </ConversationDialog>
  );
}

function RetainedRow({ item, checked, disabled, onToggle }: { item: RetainedTaskPackage; checked: boolean; disabled: boolean; onToggle: () => void }) {
  const { t } = useTranslation('settings');
  const prepared = item.preparedAt ? new Date(item.preparedAt).toLocaleDateString() : t('retention.unknownDate');
  return (
    <label className="flex gap-3 rounded-lg border border-border-subtle p-3">
      <input type="checkbox" className="mt-1" checked={checked} disabled={disabled} onChange={onToggle} />
      <span className="min-w-0 flex-1">
        <span className="block break-all text-sm">{item.sourceCwd || item.worktreeId}</span>
        <span className="block text-xs text-text-secondary">{t('retention.row', { size: size(item.bytes), date: prepared })}</span>
        {item.state !== 'ready' && (
          <span className={`block text-xs ${item.state === 'invalid' ? 'text-state-error-fg' : 'text-text-secondary'}`}>
            {t(`retention.state.${item.state}`)}
            {item.error ? ` · ${item.error}` : ''}
          </span>
        )}
      </span>
    </label>
  );
}
