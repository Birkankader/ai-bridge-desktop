import { useCallback, useEffect, useRef, useState } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { Portal } from '@/components/Portal';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type RuntimeResources, type RuntimeProcessUsage, type RuntimeTask } from '@/shared';
import { useRuntimeLabels } from './labels';
import { isPageActive, usePageActivity } from '@/pages/ChatPage/performance/usePageActivity';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';

export function formatMemory(bytes: number | null): string {
  if (bytes === null) return '—';
  return bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(2)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`;
}

function ProcessUsage({ name, usage }: { name: string; usage: RuntimeProcessUsage }) {
  return <div className="grid grid-cols-[1fr_72px_84px] gap-2 py-2 text-xs tabular-nums">
    <span className="min-w-0 truncate" title={name}>{name} <span className="text-text-tertiary">#{usage.pid}</span></span>
    <span className="text-right">{usage.cpuPercent === null ? '—' : `${usage.cpuPercent.toFixed(1)}%`}</span>
    <span className="text-right">{formatMemory(usage.rssBytes)}</span>
  </div>;
}

export default function ResourceDrawer({ onClose }: { onClose: () => void }) {
  const labels = useRuntimeLabels();
  const { t } = useTranslation('chat');
  const { navigateToSession } = useSessionContext();
  const { send, subscribe, isConnected } = useBridgeContext();
  const pageActive = usePageActivity();
  const [snapshot, setSnapshot] = useState<RuntimeResources | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const dialog = useRef<HTMLElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); closeRef.current(); }
      if (event.key === 'Tab') {
        const nodes = dialog.current?.querySelectorAll<HTMLElement>('button:not(:disabled), select:not(:disabled), [tabindex="0"]');
        if (!nodes?.length) return;
        const first = nodes[0], last = nodes[nodes.length - 1];
        if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
        if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
      }
    };
    const onFocus = (event: FocusEvent) => {
      if (event.target instanceof Node && !dialog.current?.contains(event.target)) closeButton.current?.focus();
    };
    window.addEventListener('keydown', onKey, true);
    document.addEventListener('focusin', onFocus);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      document.removeEventListener('focusin', onFocus);
      if (opener?.isConnected) opener.focus();
    };
  }, []);

  useEffect(() => {
    if (!isConnected || !pageActive) return;
    let alive = true;
    let polling = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const visible = isPageActive;
    const poll = async () => {
      if (!alive || polling || !visible()) return;
      polling = true;
      try {
        const result = await send<RuntimeResources>(MessageType.GET_RUNTIME_RESOURCES);
        if (alive) { setSnapshot(result); setError(null); }
      } catch (reason) {
        if (alive) setError(reason instanceof Error ? reason.message : String(reason));
      } finally {
        polling = false;
        if (alive && visible()) timer = setTimeout(() => { void poll(); }, 2000);
      }
    };
    const unsubscribe = subscribe(MessageType.TASK_QUEUE_CHANGED, (message) => {
      if (!Array.isArray(message.payload?.tasks)) return;
      setSnapshot((current) => current ? { ...current, tasks: message.payload!.tasks as RuntimeTask[], limit: message.payload!.limit as number } : current);
    });
    void poll();
    return () => { alive = false; if (timer) clearTimeout(timer); unsubscribe(); };
  }, [isConnected, pageActive, send, subscribe]);

  const changeLimit = useCallback(async (limit: number) => {
    setSaving(true); setError(null);
    try {
      await send(MessageType.SET_TASK_CONCURRENCY, { limit });
      setSnapshot((current) => current ? { ...current, limit } : current);
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setSaving(false); }
  }, [send]);

  const activeCount = snapshot?.tasks.filter((task) => task.slotHeld ?? ['starting', 'running', 'stopping'].includes(task.state)).length ?? 0;
  const queuedCount = snapshot?.tasks.filter((task) => task.state === 'queued').length ?? 0;
  const orderedTasks: RuntimeTask[] = [];
  const grouped = new Set<string>();
  for (const task of snapshot?.tasks ?? []) {
    if (!task.native) { orderedTasks.push(task); continue; }
    const groupKey = JSON.stringify([task.workingDir, task.native.rootSessionId, task.native.rootRunId]);
    if (grouped.has(groupKey)) continue;
    grouped.add(groupKey);
    orderedTasks.push(...snapshot!.tasks.filter(row => row.native && row.workingDir === task.workingDir && row.native.rootSessionId === task.native!.rootSessionId && row.native.rootRunId === task.native!.rootRunId)
      .sort((a, b) => Number(!!a.native?.nativeTaskId) - Number(!!b.native?.nativeTaskId) || a.createdAt - b.createdAt));
  }
  return <Portal><div className="fixed inset-0 z-50 flex justify-end bg-overlay-scrim" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <section ref={dialog} role="dialog" aria-modal="true" aria-labelledby="runtime-resources-title"
      className="w-full max-w-md h-full bg-surface-raised border-s border-border-default shadow-2xl flex flex-col text-text-primary">
      <header className="flex items-center justify-between px-5 py-4 border-b border-border-default">
        <h2 id="runtime-resources-title" className="text-sm font-semibold">{labels.title}</h2>
        <button ref={closeButton} type="button" aria-label={labels.close} className="p-1 rounded hover:bg-surface-hover" onClick={onClose}><XMarkIcon className="w-4 h-4" /></button>
      </header>
      <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4 space-y-5">
        {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
        {!isConnected && <p role="status" className="text-xs text-state-error-fg">{labels.disconnected}</p>}
        {!snapshot ? <p role="status" className="text-sm text-text-secondary">{labels.loading}</p> : <>
          <div>
            <p className="text-xs text-text-secondary mb-3 leading-relaxed">{labels.local}</p>
            <p className="text-xs text-text-secondary mb-3">{labels.connectedViews} <span className="font-medium tabular-nums">{snapshot.connectedViews}</span></p>
            <div className="grid grid-cols-[1fr_72px_84px] gap-2 text-[0.7692rem] uppercase tracking-wide text-text-tertiary">
              <span>{labels.process}</span><span className="text-right">{labels.cpu}</span><span className="text-right">{labels.memory}</span>
            </div>
            <ProcessUsage name={labels.backend} usage={snapshot.backend} />
            <div className="border-t border-border-default pt-2 mt-1">
              <h3 className="text-xs font-medium mb-1">{labels.cli}</h3>
              {snapshot.cli.length ? snapshot.cli.map((usage) => <ProcessUsage key={usage.pid} name={usage.workingDir?.split(/[\\/]/).filter(Boolean).pop() || 'Claude'} usage={usage} />)
                : <p className="text-xs text-text-tertiary py-2">{labels.noCli}</p>}
            </div>
            {snapshot.measurementError && <p className="text-xs text-state-error-fg mt-2">{snapshot.measurementError}</p>}
            <p className="text-[0.8462rem] text-text-tertiary mt-2 leading-relaxed">{labels.sampling}</p>
          </div>
          <div className="border-t border-border-default pt-4">
            <label className="flex items-center justify-between gap-4 text-sm font-medium">
              {labels.limit}<select aria-label={labels.limit} value={snapshot.limit} disabled={saving} onChange={(event) => { void changeLimit(Number(event.target.value)); }}
                className="rounded border border-border-default bg-surface-base px-2 py-1 text-sm">
                {Array.from({ length: 16 }, (_, i) => <option key={i + 1} value={i + 1}>{i + 1}</option>)}
              </select>
            </label>
            <p className="text-[0.8462rem] text-text-tertiary mt-2 leading-relaxed">{labels.limitHint}</p>
          </div>
          <div className="border-t border-border-default pt-4">
            <h3 className="text-xs font-semibold mb-2">{labels.active} {activeCount} <span className="font-normal text-text-tertiary mx-2">·</span>{labels.queued} {queuedCount}</h3>
            {!snapshot.tasks.length && <p className="text-xs text-text-tertiary py-4">{labels.empty}</p>}
            {orderedTasks.map((task) => <div key={task.id} className={`flex items-center justify-between gap-3 py-3 border-b border-border-default last:border-0 ${task.native?.nativeTaskId ? 'ps-4' : ''}`}>
              <div className="min-w-0"><p className="truncate text-xs font-medium" title={task.workingDir}>{task.workingDir.split(/[\\/]/).filter(Boolean).pop() || task.sessionId.slice(0, 8)}</p>
                <p className="text-[0.8462rem] text-text-tertiary mt-1">{labels[task.state]} · {task.sessionId.slice(0, 8)}</p>
                {task.native && <><p className="break-all text-[0.8462rem] text-text-secondary">{t(task.native.nativeTaskId ? 'delegation.resourceChild' : 'delegation.resourceRoot', { id: task.native.rootSessionId.slice(0, 8) })}</p>
                  {!!task.native.pendingPermissionCount && <p role="status" className="text-xs text-state-warning-fg">{t('delegation.reviewRequests', { count: task.native.pendingPermissionCount })}</p>}
                  <button type="button" className="mt-1 text-xs text-text-link underline" onClick={() => { navigateToSession(task.native!.rootSessionId, task.workingDir); onClose(); }}>{t('delegation.openParent')}</button></>}
              </div>
              <button type="button" disabled={task.state === 'stopping'} className="shrink-0 text-xs text-text-link hover:underline disabled:opacity-40" onClick={() => {
                void send(task.native?.nativeTaskId ? MessageType.CANCEL_NATIVE_TASK : task.state === 'queued' ? MessageType.CANCEL_QUEUED_TASK : MessageType.STOP_RUNTIME_TASK,
                  task.native?.nativeTaskId ? { workingDir: task.workingDir, rootSessionId: task.native.rootSessionId, rootRunId: task.native.rootRunId, taskId: task.native.nativeTaskId } : { taskId: task.id })
                  .catch((reason: unknown) => setError(reason instanceof Error ? reason.message : String(reason)));
              }}>{task.state === 'queued' ? labels.cancel : labels.stop}</button>
            </div>)}
          </div>
        </>}
      </div>
      {snapshot && <footer className="px-5 py-3 border-t border-border-default text-[0.7692rem] text-text-tertiary tabular-nums">
        {labels.updated} <time dateTime={new Date(snapshot.sampledAt).toISOString()}>{new Date(snapshot.sampledAt).toLocaleTimeString()}</time>
      </footer>}
    </section>
  </div></Portal>;
}
