import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { isEngineEventEnvelope, MessageType, type NativeCompactionOperation, type NativeCompactionPreview, type NativeCompactionState } from '@/shared';
import { ConversationDialog } from './ConversationDialog';
import { readableSize } from '@/utils/displayPath';
const buttonClass = 'rounded-md border border-border-default px-3 py-2 text-sm disabled:opacity-50';
const active = (operation: NativeCompactionOperation | null) => operation?.status === 'queued' || operation?.status === 'running';
function checked<T>(response: T): T {
  const value = response as T & { status?: string; error?: string };
  if (value?.status === 'error') throw new Error(value.error || 'Compaction request failed');
  return response;
}

export function NativeCompactionDialog({ onClose }: { onClose: () => void }) {
  const { currentSessionId, workingDirectory } = useSessionContext();
  const { t } = useTranslation('chat');
  return <ConversationDialog title={t('compaction.title')} onClose={onClose}>
    {currentSessionId && workingDirectory
      ? <CompactionContent key={`${currentSessionId}:${workingDirectory}`} sessionId={currentSessionId} workingDir={workingDirectory} />
      : <p className="p-4 text-sm text-text-secondary">{t('compaction.noSession')}</p>}
  </ConversationDialog>;
}

function CompactionContent({ sessionId, workingDir }: { sessionId: string; workingDir: string }) {
  const { t, i18n } = useTranslation('chat');
  const { send, subscribe } = useBridgeContext();
  const scope = useMemo(() => ({ sessionId, workingDir }), [sessionId, workingDir]);
  const [page, setPage] = useState<NativeCompactionState | null>(null);
  const [preview, setPreview] = useState<NativeCompactionPreview | null>(null);
  const [operation, setOperation] = useState<NativeCompactionOperation | null>(null);
  const [busy, setBusy] = useState<'load' | 'preview' | 'start' | 'cancel' | null>('load');
  const [error, setError] = useState('');
  const alive = useRef(true);
  const generation = useRef(0);
  const actionPending = useRef(false);
  const currentOperation = useRef<NativeCompactionOperation | null>(null);
  const journalSeq = useRef(-1);
  const seenEventSeq = useRef(-1);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const applyOperation = useCallback((next: NativeCompactionOperation | null) => {
    const current = currentOperation.current;
    if (current && (!next || (next.compactionId !== current.compactionId && next.sourceHeadSeq < current.sourceHeadSeq))) return;
    if (current && next?.compactionId === current.compactionId && !active(current) && active(next)) return;
    currentOperation.current = next; setOperation(next);
  }, []);
  const load = useCallback(async () => {
    const request = ++generation.current;
    try {
      const response = checked(await send<NativeCompactionState>(MessageType.GET_NATIVE_COMPACTION, scope));
      if (!alive.current || request !== generation.current || response.sessionId !== sessionId || response.journalSeq < Math.max(journalSeq.current, seenEventSeq.current)) return;
      journalSeq.current = response.journalSeq;
      setPage(response); applyOperation(response.operation);
    } catch (e) { if (alive.current && request === generation.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current && request === generation.current) setBusy(value => value === 'load' ? null : value); }
  }, [send, scope, sessionId, applyOperation]);
  useEffect(() => { void load(); }, [load]);
  // Active-only refresh also covers queued→running and events missed while a window was hidden.
  useEffect(() => {
    if (!active(operation)) return;
    const timer = setInterval(() => { if (!actionPending.current) void load(); }, 1500);
    return () => clearInterval(timer);
  }, [operation, load]);
  useEffect(() => {
    const unsubscribe = subscribe(MessageType.ENGINE_EVENT, message => {
      if (!isEngineEventEnvelope(message.payload) || message.payload.sessionId !== sessionId) return;
      const envelope = message.payload;
      if (envelope.seq <= seenEventSeq.current) return;
      seenEventSeq.current = envelope.seq;
      const event = envelope.event;
      if (event.type.startsWith('compaction_')) {
        if ('compactionId' in event && currentOperation.current && event.compactionId !== currentOperation.current.compactionId
          && (event.type !== 'compaction_started' || event.sourceHeadSeq < currentOperation.current.sourceHeadSeq)) return;
        setPreview(null);
        if (event.type === 'compaction_started') applyOperation({ ...event, status: 'queued' });
        // The commit may still wait for the disk: the core says `completed` once it is saved.
        if (event.type === 'compaction_committed') applyOperation({ ...event, status: 'running' });
        if (event.type === 'compaction_finished' && currentOperation.current?.compactionId === event.compactionId) {
          applyOperation({ ...currentOperation.current, status: event.status, error: event.error });
        }
        void load();
      } else if (envelope.seq > journalSeq.current) {
        // Any new context invalidates a local preview. The server rechecks its opaque token too.
        setPreview(null);
        if (event.type === 'turn_ended' || event.type === 'checkpoint_restore_finished') void load();
      }
    });
    const reload = subscribe(MessageType.SESSION_LOADED, message => {
      if (message.payload?.sessionId === sessionId && !message.payload?.prepend) { setPreview(null); void load(); }
    });
    const mcpChanged = subscribe(MessageType.NATIVE_MCP_SERVERS_UPDATED, () => {
      setPreview(null); setPage(value => value ? { ...value, canCompact: false, accounting: { ...value.accounting, toolsetStale: true } } : value);
      void load();
    });
    return () => { unsubscribe(); reload(); mcpChanged(); };
  }, [subscribe, sessionId, load, applyOperation]);

  const showPreview = async () => {
    if (actionPending.current || active(currentOperation.current)) return;
    actionPending.current = true; setBusy('preview'); setError(''); setPreview(null);
    const request = ++generation.current;
    try {
      const response = checked(await send<NativeCompactionPreview>(MessageType.PREVIEW_NATIVE_COMPACTION, scope));
      if (!alive.current || request !== generation.current || response.sessionId !== sessionId || response.journalSeq < Math.max(journalSeq.current, seenEventSeq.current)) return;
      journalSeq.current = response.journalSeq; setPage(response); applyOperation(response.operation); setPreview(response);
    } catch (e) { if (alive.current && request === generation.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current) { actionPending.current = false; setBusy(null); } }
  };
  const start = async () => {
    if (actionPending.current || active(currentOperation.current) || !preview?.previewId || !preview.canCompact || preview.accounting.toolsetStale) return;
    const compactionId = preview.previewId;
    actionPending.current = true; generation.current++; setBusy('start'); setError(''); setPreview(null);
    applyOperation({ compactionId, status: 'queued', sourceHeadSeq: preview.journalSeq,
      coveredThroughSeq: preview.coveredThroughSeq!, beforeContextJsonBytes: preview.accounting.contextJsonBytes });
    try {
      const response = checked(await send<NativeCompactionOperation>(MessageType.COMPACT_NATIVE_CONTEXT, { ...scope, previewId: compactionId }));
      if (alive.current && response.compactionId === compactionId && currentOperation.current?.compactionId === compactionId) applyOperation(response);
    } catch (e) {
      if (alive.current && currentOperation.current?.compactionId === compactionId && active(currentOperation.current)) {
        // An ACK can be lost after acceptance. Recover state before offering another preview/start.
        currentOperation.current = null; setOperation(null); setPage(null);
        setError(`${e instanceof Error ? e.message : String(e)} ${t('compaction.refreshHint')}`);
      }
    } finally { if (alive.current) { actionPending.current = false; setBusy(null); void load(); } }
  };
  const cancel = async () => {
    const target = currentOperation.current;
    if (actionPending.current || !active(target) || !target) return;
    actionPending.current = true; setBusy('cancel'); setError('');
    try {
      const response = checked(await send<NativeCompactionOperation>(MessageType.CANCEL_NATIVE_COMPACTION, { ...scope, compactionId: target.compactionId }));
      if (alive.current && response.compactionId === target.compactionId && currentOperation.current?.compactionId === target.compactionId) applyOperation(response);
    } catch (e) { if (alive.current && currentOperation.current?.compactionId === target.compactionId) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current) { actionPending.current = false; setBusy(null); void load(); } }
  };
  const accounting = page?.accounting;
  const usage = accounting?.lastProviderUsage;
  /** A byte count in plain words: the number, then its translated unit. */
  const size = (bytes: number) => {
    const { value, unit } = readableSize(bytes, i18n.language);
    return t('compaction.sizeWithUnit', { value, unit: t(`compaction.unit.${unit}`) });
  };
  return <div className="space-y-4 overflow-auto p-4" aria-busy={!!busy}>
    <p className="text-sm text-text-secondary">{t('compaction.explanation')}</p>
    <p className="text-xs text-text-tertiary">{t('compaction.historyKept')}</p>
    {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
    {accounting && <section aria-label={t('compaction.accounting')} className="space-y-1 text-sm">
      {/* Plain words first; the exact figures are one click away, not the headline. */}
      <p>{t('compaction.conversationSize', { size: size(accounting.contextJsonBytes) })}</p>
      <details data-technical-details>
        <summary className="cursor-pointer text-xs text-text-secondary">{t('compaction.technicalDetails')}</summary>
        <div className="mt-1 space-y-1">
          <p className="text-xs">{t('compaction.contextBytes', { bytes: accounting.contextJsonBytes.toLocaleString(i18n.language), count: accounting.messageCount })}</p>
          {accounting.toolsetId && <><p className="break-all font-mono text-xs">{t('compaction.toolset', { id: accounting.toolsetId })}</p>
            <p className="text-xs text-text-secondary">{t(accounting.toolsetSource === 'last_request' ? 'compaction.lastRequestToolset' : 'compaction.builtinToolset')}</p></>}
          {accounting.toolsetStale && <p role="alert" className="text-xs text-state-warning-fg">{t('compaction.staleToolset')}</p>}
          <p className="text-xs text-text-secondary">{t('compaction.unknownLimit')}</p>
          {usage && <p className="break-all text-xs text-text-secondary">{t('compaction.providerUsage', { purpose: t(`compaction.purpose.${usage.purpose}`), model: usage.model,
            prompt: usage.promptTokens ?? t('compaction.unknown'), completion: usage.completionTokens ?? t('compaction.unknown'), requestId: usage.requestId })}</p>}
          {usage?.cachedPromptTokens != null && <p className="text-xs text-text-secondary">{t('compaction.providerCache', { cached: usage.cachedPromptTokens })}</p>}
        </div>
      </details>
    </section>}
    {operation && <section role="status" className="space-y-2 rounded-lg border border-border-default p-3">
      <p className="text-sm font-medium">{t(`compaction.status.${operation.status}`)}</p>
      {active(operation) ? <>
        <p className="text-xs text-text-secondary">{t('compaction.closeHint')}</p>
        <button type="button" className={buttonClass} disabled={!!busy} onClick={() => void cancel()}>{t(busy === 'cancel' ? 'compaction.cancelling' : 'compaction.cancel')}</button>
      </> : <>
        {operation.status !== 'completed' && <p className="text-xs text-text-secondary">{t('compaction.priorContextKept')}</p>}
        {operation.error && <p className="text-sm text-state-error-fg">{operation.error}</p>}
        {operation.beforeContextJsonBytes !== undefined && operation.afterContextJsonBytes !== undefined && <p className="text-sm">{t('compaction.sizeChange', {
          before: size(operation.beforeContextJsonBytes),
          after: size(operation.afterContextJsonBytes),
        })}</p>}
        {operation.summary && <details><summary className="cursor-pointer text-sm">{t('compaction.summary')}</summary><p className="mt-2 whitespace-pre-wrap break-words text-sm">{operation.summary}</p></details>}
      </>}
    </section>}
    {!active(operation) && <>
      {/* A disabled button with no reason reads as a bug: the reason replaces it. */}
      {page && !page.canCompact && <p role="status" className="text-sm text-text-secondary">{page.reason || t('compaction.insufficientHistory')}</p>}
      <div className="flex flex-wrap gap-2">
        {page?.canCompact && !page.accounting.toolsetStale && (
          <button type="button" className={buttonClass} disabled={!!busy} onClick={() => void showPreview()}>{t('compaction.preview')}</button>
        )}
        <button type="button" className={buttonClass} disabled={!!busy} onClick={() => { setPreview(null); setError(''); setBusy('load'); void load(); }}>{t('compaction.refresh')}</button>
      </div>
    </>}
    {preview && <section aria-label={t('compaction.preview')} className="space-y-3 rounded-lg border border-border-subtle p-3">
      <p className="text-sm">{t('compaction.turnCounts', { compacted: preview.compactedTurnCount, retained: preview.retainedTurnCount })}</p>
      {!preview.canCompact && <p className="text-sm">{preview.reason || t('compaction.insufficientHistory')}</p>}
      <p className="text-xs text-text-secondary">{t('compaction.oneRequest')}</p>
      <button type="button" className={`${buttonClass} bg-accent-primary text-text-inverse`} disabled={!!busy || !preview.canCompact || !preview.previewId || active(operation) || preview.accounting.toolsetStale} onClick={() => void start()}>{t('compaction.start')}</button>
    </section>}
  </div>;
}
