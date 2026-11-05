import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { isEngineEventEnvelope, MessageType, type NativeCheckpointFile, type NativeCheckpointPreview, type NativeWorkspaceSnapshotRoot, type NativeCheckpointsResponse, type NativeRestoreResult, type NativeRestoreState } from '@/shared';
import { DiffCards } from '@/components/ReviewSheet/DiffCards';
import { buildDiffCards, diffOfTexts } from '@/components/ReviewSheet/diffRows';
import { ConversationDialog } from './ConversationDialog';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useWorkflowStateOrNull } from '@/contexts/WorkflowStateContext';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { projectRelativePath } from '@/pages/ChatPage/message-renderers/stepSummary';

const buttonClass = 'rounded-md border border-border-default px-3 py-2 text-sm disabled:opacity-50';

/** Some handlers report refusal in an ACK; keep that distinct from a preview or result. */
function checked<T>(response: T): T {
  const value = response as T & { status?: string; error?: string };
  if (value?.status === 'error') throw new Error(value.error || 'Checkpoint request failed');
  return response;
}

/**
 * One file of the restore preview: the path as the project names it (the whole
 * path is the tooltip), its encoding only when it is not UTF-8, and the exact
 * before/after recorded for it.
 */
function FilePreview({ file, workingDir }: { file: NativeCheckpointFile; workingDir: string }) {
  const { t } = useTranslation('chat');
  const cards = useMemo(() => buildDiffCards(diffOfTexts(file.path, file.beforeText, file.afterText)), [file]);
  const encoding = file.encoding && file.encoding.toLowerCase() !== 'utf-8' ? ` · ${file.encoding}` : '';
  return <details className="rounded-lg border border-border-subtle p-3" open>
    <summary className="break-all text-sm font-medium" title={file.path}>
      {projectRelativePath(file.path, workingDir)}{encoding}{file.action === 'delete' ? ` · ${t('checkpoints.deleteFile')}` : ''}{file.source === 'command' ? ` · ${t('checkpoints.snapshot.commandFile')}` : ''}
    </summary>
    {file.conflict && <p role="alert" className="my-2 text-sm text-state-error-fg">{file.conflict}</p>}
    {file.binary || file.textOmitted
      ? <p className="mt-2 text-xs text-text-secondary">{t(file.binary ? 'checkpoints.snapshot.binary' : 'checkpoints.snapshot.textOmitted')}</p>
      : <div className="mt-2"><DiffCards cards={cards} filePath={file.path} /></div>}
  </details>;
}

/** What the snapshots hold and what they do not: a restore must never look more complete than it is. */
function SnapshotCoverage({ roots }: { roots: NativeWorkspaceSnapshotRoot[] }) {
  const { t } = useTranslation('chat');
  return <div role="note" className="space-y-1 rounded-lg border border-border-default p-3 text-sm text-text-secondary">
    {roots.map(root => <div key={root.root} className="space-y-1">
      <p className="break-all">{t(`checkpoints.snapshot.status.${root.status}`, { root: root.root })}{root.note ? ` (${root.note})` : ''}</p>
      {root.partial && <p role="alert" className="text-state-warning-fg">{t('checkpoints.snapshot.partial')}</p>}
      {root.skippedCount > 0 && <details>
        <summary>{t('checkpoints.snapshot.skipped', { count: root.skippedCount })}</summary>
        {root.skipped.map(file => <p key={file.path} className="break-all text-xs">{file.path} · {t(`checkpoints.snapshot.skipReason.${file.reason}`, { defaultValue: file.reason })}</p>)}
      </details>}
      {root.left.length > 0 && <div>
        <p>{t('checkpoints.snapshot.left')}</p>
        {root.left.map(file => <p key={file.path} className="break-all text-xs">{file.path} · {t(`checkpoints.snapshot.leftReason.${file.reason}`, { defaultValue: file.reason })}</p>)}
      </div>}
    </div>)}
    <p className="text-xs">{t('checkpoints.snapshot.limits')}</p>
  </div>;
}

/** A new keyed scope discards every in-flight response when the session changes. */
export interface NativeChildCheckpointScope { sessionId: string; workingDir: string; rootSessionId: string; rootRunId: string; taskId: string }
/**
 * With [onUndone] the dialog is "Undo this turn": the same preview and confirmation as a restore, and
 * when the files are back, or a turn had none to put back, it hands over to take the conversation back
 * (a fork ending before the send, which leaves this chat as it is). Only a restore that finished as
 * `completed` hands over: a cancelled or failed one, or one that needs recovery, stops here with its
 * files accounted for in the result, and the conversation stays where it is.
 *
 * In `regenerate` mode it is the same restore in front of Regenerate and Edit and resend: the
 * hand-over sends the message again instead of forking. A turn that left no file to put back does not
 * ask: the dialog hands over and closes at once.
 */
export function NativeCheckpointsDialog({ onClose, messageId, childScope, onUndone, mode }: { onClose: () => void; messageId?: string; childScope?: NativeChildCheckpointScope; onUndone?: (restored?: boolean) => void; mode?: 'undo' | 'regenerate' }) {
  const { currentSessionId, workingDirectory } = useSessionContext();
  const { t } = useTranslation('chat');
  const native = useNativeTasks();
  const workflow = useWorkflowStateOrNull();
  // Only a chat that really delegated work has child checkpoints to explain.
  const hasChildren = !!native?.group?.tasks.length;
  return <ConversationDialog title={t(onUndone ? (mode === 'regenerate' ? 'regenerate.title' : 'undoTurn.title') : 'checkpoints.title')} onClose={onClose}>
    {!childScope && hasChildren && <div className="space-y-2 px-4 pt-4 text-sm text-text-secondary"><p>{t('delegation.rootCheckpointScope')}</p>
      {workflow && <button type="button" className="text-text-link underline" onClick={() => { onClose(); workflow.openPanel(); }}>{t('delegation.checkpoints')}</button>}
    </div>}
    {(childScope?.sessionId ?? currentSessionId) && (childScope?.workingDir ?? workingDirectory)
      ? <CheckpointContent key={`${childScope?.sessionId ?? currentSessionId}:${childScope?.workingDir ?? workingDirectory}`} sessionId={childScope?.sessionId ?? currentSessionId!} workingDir={childScope?.workingDir ?? workingDirectory!} childScope={childScope} messageId={messageId} onUndone={onUndone} mode={mode} onClose={onClose} />
      : <p className="p-4 text-sm text-text-secondary">{t('checkpoints.noSession')}</p>}
  </ConversationDialog>;
}

function CheckpointContent({ sessionId, workingDir, messageId, childScope, onUndone, mode, onClose }: { sessionId: string; workingDir: string; messageId?: string; childScope?: NativeChildCheckpointScope; onUndone?: (restored?: boolean) => void; mode?: 'undo' | 'regenerate'; onClose: () => void }) {
  const regenerating = mode === 'regenerate';
  const flow = regenerating ? 'regenerate' : 'undoTurn';
  const { t, i18n } = useTranslation('chat');
  const { send, subscribe } = useBridgeContext();
  const { confirmDialog, confirm } = useConfirmDialog();
  const [page, setPage] = useState<NativeCheckpointsResponse | null>(null);
  const [preview, setPreview] = useState<NativeCheckpointPreview | null>(null);
  const [selected, setSelected] = useState('');
  const [busy, setBusy] = useState<'list' | 'preview' | 'restore' | null>('list');
  const [active, setActive] = useState<NativeRestoreState | null>(null);
  const [result, setResult] = useState<NativeRestoreResult | null>(null);
  const [error, setError] = useState('');
  const [cancelling, setCancelling] = useState(false);
  // Undo of a turn the ledger has no row for: it wrote no file, so only the conversation goes back.
  const [noCheckpoint, setNoCheckpoint] = useState(false);
  const alive = useRef(true);
  const listGeneration = useRef(0);
  const previewGeneration = useRef(0);
  const autoSelected = useRef(false);
  const scope = useMemo(() => ({ sessionId, workingDir, ...(childScope ? { nativeTask: { rootSessionId: childScope.rootSessionId, rootRunId: childScope.rootRunId, taskId: childScope.taskId } } : {}) }), [sessionId, workingDir, childScope]);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);

  const load = useCallback(async () => {
    const generation = ++listGeneration.current;
    try {
      const response = checked(await send<NativeCheckpointsResponse>(MessageType.GET_NATIVE_CHECKPOINTS, scope));
      if (!alive.current || generation !== listGeneration.current) return;
      setPage(response);
      setActive(response.restore?.status === 'running' || response.restore?.status === 'preparing' ? response.restore : null);
      if (response.restore && ['completed', 'cancelled', 'failed', 'recovery_required'].includes(response.restore.status)) {
        setResult(response.restore as NativeRestoreResult);
      }
    } catch (e) { if (alive.current && generation === listGeneration.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current && generation === listGeneration.current) setBusy(current => current === 'list' ? null : current); }
  }, [send, scope]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => {
    const unsubscribe = subscribe(MessageType.ENGINE_EVENT, message => {
      if (!isEngineEventEnvelope(message.payload) || message.payload.sessionId !== sessionId) return;
      const event = message.payload.event;
      if (event.type === 'checkpoint_recorded') {
        previewGeneration.current++; setPreview(null);
        setBusy(current => current === 'preview' ? null : current);
      }
      if (event.type === 'checkpoint_restore_started') {
        previewGeneration.current++;
        setPreview(null);
        setResult(null);
        setBusy(current => current === 'preview' ? null : current);
        setActive({ ...event, status: 'running', files: [] });
      }
      if (event.type === 'checkpoint_restore_finished') {
        setActive(null); setResult(event); setBusy(null); setCancelling(false);
      }
      if (event.type.startsWith('checkpoint_')) void load();
    });
    const reload = subscribe(MessageType.SESSION_LOADED, message => { if (message.payload?.sessionId === sessionId && !message.payload?.prepend) {
      previewGeneration.current++; setPreview(null); setBusy(current => current === 'preview' ? null : current); void load();
    } });
    return () => { unsubscribe(); reload(); };
  }, [subscribe, sessionId, load]);

  const showPreview = useCallback(async (checkpointId: string) => {
    const generation = ++previewGeneration.current;
    setSelected(checkpointId); setBusy('preview'); setPreview(null); setResult(null); setError('');
    try {
      const response = checked(await send<NativeCheckpointPreview>(MessageType.PREVIEW_NATIVE_CHECKPOINT, { ...scope, checkpointId }));
      if (alive.current && generation === previewGeneration.current) setPreview(response);
    } catch (e) { if (alive.current && generation === previewGeneration.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current && generation === previewGeneration.current) setBusy(null); }
  }, [send, scope]);
  useEffect(() => {
    if (!messageId || !page || autoSelected.current) return;
    autoSelected.current = true;
    const checkpoint = page.checkpoints.find(row => row.messageId === messageId);
    if (checkpoint && !page.recovery && !active) void showPreview(checkpoint.checkpointId);
    else if (!checkpoint && onUndone) setNoCheckpoint(true);
    else if (!checkpoint) setError(t('checkpoints.noCheckpoint'));
  }, [messageId, page, active, showPreview, t, onUndone]);

  const restore = async (resolution?: 'rollback' | 'keep_current') => {
    const recovery = page?.recovery;
    const restoreId = resolution ? recovery?.restoreId : preview?.previewId;
    if (!restoreId || busy || active) return;
    // Regenerating takes this one turn back; the files of any other turn are not ours to write.
    if (regenerating && !resolution && !isTargetCheckpoint(preview?.checkpointId)) {
      setError(t('regenerate.otherTurn'));
      return;
    }
    setBusy('restore'); setError(''); setResult(null);
    setActive({ restoreId, checkpointId: recovery?.checkpointId ?? preview!.checkpointId, status: 'running', files: [] });
    // Retrying after a timeout must use GET state or a fresh preview; never guess whether writes finished.
    setPreview(null); previewGeneration.current++;
    try {
      const response = checked(await send<NativeRestoreResult>(resolution ? MessageType.RESOLVE_NATIVE_CHECKPOINT_RESTORE : MessageType.RESTORE_NATIVE_CHECKPOINT,
        { ...scope, ...(resolution ? { restoreId, resolution } : { previewId: restoreId }) }, { timeout: 60_000 }));
      if (!alive.current) return;
      setResult(response); setActive(null);
      if (!resolution && response.status === 'completed') onUndone?.(true);
    } catch (e) { if (alive.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current) { setBusy(null); setCancelling(false); void load(); } }
  };
  const cancel = async () => {
    if (!active || cancelling) return;
    setCancelling(true);
    try { checked(await send(MessageType.CANCEL_NATIVE_CHECKPOINT_RESTORE, { ...scope, restoreId: active.restoreId })); }
    catch (e) { if (alive.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current) { setCancelling(false); void load(); } }
  };
  const recovery = page?.recovery;
  /** Whether a checkpoint is the one of the turn being regenerated. */
  function isTargetCheckpoint(checkpointId: string | undefined) {
    return !!checkpointId && !!page?.checkpoints.some(row => row.checkpointId === checkpointId && row.messageId === messageId);
  }
  // Regenerating lists only the turn it takes back; the full list is for restoring a chosen turn.
  const rows = regenerating && messageId ? page?.checkpoints.filter(row => row.messageId === messageId) : page?.checkpoints;
  const blocked = !!busy || !!active || !!recovery;
  /** A local, readable date for a recorded turn; the raw timestamp stays in the tooltip. */
  const day = (iso: string) => {
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return iso;
    try {
      return new Intl.DateTimeFormat(i18n.language, { dateStyle: 'medium', timeStyle: 'short' }).format(date);
    } catch {
      return date.toLocaleString();
    }
  };
  // Restoring writes files, so it is one action per turn and it asks first.
  const restoreAfterConfirm = async () => {
    const ok = await confirm({
      title: t(onUndone ? `${flow}.confirmTitle` : 'checkpoints.confirmTitle'),
      message: t(onUndone ? `${flow}.confirmMessage` : 'checkpoints.confirmMessage'),
      confirmLabel: t(onUndone ? (regenerating ? 'regenerate.confirmButton' : 'undoTurn.button') : 'checkpoints.restore'),
      variant: 'danger',
    });
    if (ok) await restore();
  };
  // Nothing to write: a turn the ledger has no row for, or one whose files are already as they were.
  const nothingToRestore = !!onUndone && !busy && !active && !recovery
    && (noCheckpoint || (!!preview && preview.files.length === 0 && preview.conflicts.length === 0));
  // Regenerating asks nothing when there is nothing to put back: hand over once and close.
  const handedOver = useRef(false);
  useEffect(() => {
    if (!regenerating || !nothingToRestore || handedOver.current) return;
    handedOver.current = true;
    onUndone?.(false);
    onClose();
  }, [regenerating, nothingToRestore, onUndone, onClose]);
  const undoConversationOnly = async () => {
    const ok = await confirm({
      title: t('undoTurn.confirmTitle'),
      message: t('undoTurn.noFiles'),
      confirmLabel: t('undoTurn.button'),
      variant: 'danger',
    });
    if (ok) onUndone?.();
  };
  return <div className="space-y-4 overflow-auto p-4" aria-busy={!!busy}>
    {onUndone && <p className="text-sm">{t(`${flow}.explains`)}</p>}
    {/* Three paragraphs, one size: they are one explanation of what this list
        covers, not three levels of it. */}
    <p className="text-sm text-text-secondary">{t('checkpoints.coverage')}</p>
    <p className="text-sm text-text-secondary">{t('checkpoints.historyKept')}</p>
    {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
    {active && <div role="status" className="space-y-2 rounded-lg border border-border-default p-3">
      <p className="text-sm">{t('checkpoints.restoring')}</p>
      <p className="text-xs text-text-secondary">{t('checkpoints.closeHint')}</p>
      {active.files.map(file => <p key={file.path} className="break-all text-xs">{file.path}: {file.status}{file.error ? ` · ${file.error}` : ''}</p>)}
      <button type="button" disabled={cancelling} className={buttonClass} onClick={() => void cancel()}>{t(cancelling ? 'checkpoints.cancelling' : 'checkpoints.cancel')}</button>
    </div>}
    {result && <div role="status" className="space-y-1 rounded-lg border border-border-default p-3">
      <p className="text-sm">{t(`checkpoints.result.${result.status}`)}</p>
      {result.error && <p className="text-sm text-state-error-fg">{result.error}</p>}
      {result.files.map(file => <p key={file.path} className="break-all text-xs">{file.path}: {file.status}{file.error ? ` · ${file.error}` : ''}</p>)}
    </div>}
    {recovery && <div role="alert" className="space-y-3 rounded-lg border border-state-warning-fg p-3">
      <p className="text-sm">{t('checkpoints.recovery')}</p>
      {recovery.error && <p className="text-sm">{recovery.error}</p>}
      {recovery.files.map(file => <p key={file.path} className="break-all text-xs">{file.path}: {file.status}{file.error ? ` · ${file.error}` : ''}</p>)}
      <div className="flex flex-wrap gap-2">
        <button type="button" disabled={!!busy || !!active} onClick={() => void restore('rollback')} className={buttonClass}>{t('checkpoints.rollback')}</button>
        <button type="button" disabled={!!busy || !!active} onClick={() => void restore('keep_current')} className={buttonClass}>{t('checkpoints.keepCurrent')}</button>
      </div><p className="text-xs text-text-secondary">{t('checkpoints.keepHint')}</p>
    </div>}
    <div className="flex items-center justify-between gap-2"><h3 className="text-sm font-medium">{t('checkpoints.turns')}</h3><button type="button" disabled={!!busy} onClick={() => { setPreview(null); previewGeneration.current++; void load(); }} className={buttonClass}>{t('checkpoints.refresh')}</button></div>
    {page?.checkpoints.length === 0 && <p className="text-sm text-text-secondary">{t('checkpoints.empty')}</p>}
    {/* One row per turn with one action: see what restoring would write, then
        answer the confirmation. The whole row is not the button, so the two
        actions cannot be mistaken for each other. */}
    {rows?.map(checkpoint => <div key={checkpoint.checkpointId} data-checkpoint={checkpoint.checkpointId}
      className={`rounded-lg border p-3 ${selected === checkpoint.checkpointId ? 'border-accent-primary' : 'border-border-subtle'}`}>
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <p className="m-0 truncate text-sm">{checkpoint.label}</p>
          <p className="m-0 text-xs text-text-secondary" title={checkpoint.createdAt}>
            {day(checkpoint.createdAt)} · {t('checkpoints.files', { count: checkpoint.fileCount })}
            {checkpoint.commandCount > 0 ? ` · ${t('checkpoints.commands', { count: checkpoint.commandCount })}` : ''}
            {checkpoint.commandFileCount ? ` · ${t('checkpoints.snapshot.commandFiles', { count: checkpoint.commandFileCount })}` : ''}
            {/* A recorded turn needs no word of its own; anything else does. */}
            {checkpoint.status && checkpoint.status !== 'recorded' ? ` · ${t('checkpoints.stateNeedsAttention')}` : ''}
          </p>
        </div>
        <button type="button" disabled={blocked} onClick={() => void showPreview(checkpoint.checkpointId)}
          aria-pressed={selected === checkpoint.checkpointId} className={buttonClass}>
          {t('checkpoints.previewThisTurn')}
        </button>
      </div>
    </div>)}
    {busy === 'preview' && <p role="status" className="text-sm">{t('checkpoints.previewing')}</p>}
    {nothingToRestore && !regenerating && <section className="space-y-3">
      <p className="text-sm text-text-secondary">{t('undoTurn.noFiles')}</p>
      <button type="button" onClick={() => void undoConversationOnly()} className={`${buttonClass} bg-accent-primary text-text-inverse`}>{t('undoTurn.button')}</button>
    </section>}
    {preview && !nothingToRestore && <section className="space-y-3" aria-label={t('checkpoints.preview')}>
      <h3 className="text-sm font-medium">{t('checkpoints.preview')}</h3>
      {/* What the action will do, before it does it. */}
      <p className="text-sm text-text-secondary">{t('checkpoints.restoreExplains')}</p>
      <p className="text-xs text-text-secondary">{t('checkpoints.diffDirection')}</p>
      {preview.commands.length > 0 && <div role="note" className="space-y-1 rounded-lg border border-border-default p-3">
        <p className="text-sm">{t('checkpoints.commandCount', { count: preview.commands.length })}</p>
        <p className="text-sm text-text-secondary">{t('checkpoints.commandEffectsDetail')}</p>
        {preview.commandInspectionRequired && <p role="alert" className="text-sm text-state-warning-fg">{t('checkpoints.commandUnknown')}</p>}
      </div>}
      {!!preview.workspaceSnapshot?.roots.length && <SnapshotCoverage roots={preview.workspaceSnapshot.roots} />}
      {preview.conflicts.map((conflict, index) => <p role="alert" key={`${conflict.path}:${index}`} className="break-all text-sm text-state-error-fg">{conflict.path}: {conflict.reason}</p>)}
      {preview.files.map(file => <FilePreview key={file.path} file={file} workingDir={workingDir} />)}
      {!preview.canRestore && <p role="alert" className="text-sm text-state-warning-fg">{t('checkpoints.blocked')}</p>}
      <button type="button" disabled={blocked || !preview.canRestore || !!preview.conflicts.length || preview.files.some(file => !!file.conflict)} onClick={() => void restoreAfterConfirm()} className={`${buttonClass} bg-accent-primary text-text-inverse`}>{t(onUndone ? (regenerating ? 'regenerate.confirmButton' : 'undoTurn.button') : 'checkpoints.restore')}</button>
    </section>}
    {confirmDialog}
  </div>;
}
