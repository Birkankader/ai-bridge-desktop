import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useChatInputFocus } from '@/contexts/ChatInputFocusContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { i18n, useTranslation } from '@/i18n';
import { isNativeTaskTerminal, MessageType, type NativeTask, type NativeTaskChangedFile, type NativeTaskChangesPage, type NativeTaskGroup, type NativeTaskMerge, type NativeTaskStatus } from '@/shared';
import type { NativeGoal } from '@/types';
import { useNow } from '@/hooks/useNow';
import { topLayerDepth } from '@/components/Dialog';
import { AgentMark } from '@/components/Identity';
import { readableSize } from '@/utils/displayPath';
import { limitText, NativeTaskDetailDialog, NativeUsage, TaskPermission, TaskSummary } from '../BackgroundTasksPanel/NativeTasks';
import { useHistoricalNativeTaskGroup, useNativeTaskRuns } from '../BackgroundTasksPanel/useNativeTaskRuns';
import { BOARD_MAX_PX, BOARD_MIN_PX, clampBoardWidth, persistBoardWidth, subscribeBoard, takeBoardFocusRequest } from './boardState';
import { Select } from '@/components/Select';

const button = 'rounded border border-border-default px-2 py-1 text-xs hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

/** The six states a card shows; the exact one stays in the card's details. */
export type BoardStatus = 'queued' | 'running' | 'waiting' | 'done' | 'failed' | 'stopped';

export function boardStatus(status: NativeTaskStatus): BoardStatus {
  switch (status) {
    case 'queued': return 'queued';
    case 'waiting_permission': return 'waiting';
    case 'completed': return 'done';
    case 'cancelled':
    case 'interrupted': return 'stopped';
    case 'failed':
    case 'budget_exhausted':
    case 'uncertain': return 'failed';
    default: return 'running';
  }
}

const STATUS_CLASS: Record<BoardStatus, string> = {
  queued: 'border-border-default text-text-secondary',
  running: 'border-text-link text-text-link',
  waiting: 'border-state-pending-border bg-state-pending-bg text-text-primary',
  done: 'border-state-success-fg text-state-success-fg',
  failed: 'border-state-error-fg text-state-error-fg',
  stopped: 'border-border-default text-text-tertiary',
};

/** Elapsed time as a clock, the same in every language: 0:42, 12:05, 1:02:09. */
export function clockText(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, '0');
  return hours ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
}

function compact(value: number): string {
  try {
    return new Intl.NumberFormat(i18n.language, { notation: 'compact', maximumFractionDigits: 1 }).format(value);
  } catch {
    return String(value);
  }
}

function useSize() {
  const { t } = useTranslation('chat');
  return (bytes: number) => {
    const { value, unit } = readableSize(bytes, i18n.language);
    return t('compaction.sizeWithUnit', { value, unit: t(`compaction.unit.${unit}`) });
  };
}

/** The changed files of a finished task with their line counts, read when the user opens the list. */
function TaskChangedFiles({ task, count }: { task: NativeTask; count: number }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const { workingDirectory } = useSessionContext();
  const [files, setFiles] = useState<NativeTaskChangedFile[] | null>(null);
  const [error, setError] = useState('');
  const asked = useRef(false);
  const load = () => {
    if (asked.current || !workingDirectory) return;
    asked.current = true;
    void send<NativeTaskChangesPage>(MessageType.GET_NATIVE_TASK_CHANGES, { workingDir: workingDirectory, rootSessionId: task.rootSessionId, rootRunId: task.rootRunId, taskId: task.taskId, offset: 0 })
      .then(page => setFiles(page.files))
      .catch(reason => setError(String(reason instanceof Error ? reason.message : reason)));
  };
  return <details onToggle={event => { if ((event.currentTarget as HTMLDetailsElement).open) load(); }}>
    <summary className="cursor-pointer text-xs text-text-link">{t('taskBoard.changes', { value: count })}</summary>
    {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
    {!files && !error && <p role="status" className="text-xs text-text-secondary">{t('delegation.loading')}</p>}
    {files && <ul className="mt-1 space-y-0.5">
      {files.map(file => <li key={file.fileId} className="flex items-baseline gap-2 text-xs">
        <span className="min-w-0 flex-1 truncate" dir="ltr" title={file.path}>{file.path}</span>
        {file.lines
          ? <span className="shrink-0 tabular-nums" aria-label={t('taskBoard.lines', { added: file.lines.added, removed: file.lines.removed })}>
            <span className="text-state-success-fg">+{file.lines.added}</span> <span className="text-state-error-fg">−{file.lines.removed}</span></span>
          : <span className="shrink-0 text-text-tertiary">{t('taskBoard.noLines')}</span>}
      </li>)}
      {count > files.length && <li className="text-xs text-text-secondary">{t('taskBoard.moreFiles', { value: count - files.length })}</li>}
    </ul>}
  </details>;
}

function TaskCard({ task, now, live, onDetails }: { task: NativeTask; now: number; live: boolean; onDetails: () => void }) {
  const native = useNativeTasks();
  const { t } = useTranslation('chat');
  const { navigateToSession, workingDirectory } = useSessionContext();
  const size = useSize();
  const [error, setError] = useState('');
  const status = boardStatus(task.status);
  const started = task.startedAt ? Date.parse(task.startedAt) : NaN;
  const ended = task.endedAt ? Date.parse(task.endedAt) : now;
  const tokens = task.usage.knownPromptTokens + task.usage.knownCompletionTokens;
  const changed = task.result?.changes?.state === 'ready' ? task.result.changes.changedFiles ?? 0 : 0;
  const meta = [
    Number.isFinite(started) && t('taskBoard.elapsed', { time: clockText(ended - started) }),
    t('taskBoard.requests', { value: task.usage.requests }),
    t('taskBoard.tokens', { value: compact(tokens) }),
    task.workspace?.totalBytes !== undefined && t('taskBoard.worktree', { size: size(task.workspace.totalBytes) }),
  ].filter(Boolean).join(' · ');
  return <article data-task-card={task.taskId} aria-label={task.title} className="space-y-2 rounded-lg border border-border-default bg-surface-base p-3">
    <div className="flex flex-wrap items-center gap-1.5">
      <span className="flex max-w-full items-center gap-1 rounded bg-surface-raised py-0.5 pe-1.5 ps-0.5 text-2xs text-text-secondary">
        <AgentMark name={task.agent} />
        <span className="min-w-0 truncate" dir="auto">{task.agent ?? t('taskBoard.generalAgent')}</span>
      </span>
      {/* Only a task on its agent's own model names one: a plain task runs on the chat's. */}
      {task.model && <span data-task-model dir="ltr" title={task.model} className="max-w-full truncate rounded bg-surface-raised px-1.5 py-0.5 font-mono text-2xs text-text-secondary">{task.model}</span>}
      <span className={`rounded border px-1.5 py-0.5 text-2xs ${STATUS_CLASS[status]}`}>{t(`taskBoard.status.${status}`)}</span>
    </div>
    <button type="button" className="block min-w-0 max-w-full break-words text-start text-sm font-semibold text-text-link" onClick={onDetails}>{task.title}</button>
    {task.progress && <div className="space-y-0.5 text-xs" data-task-progress>
      <p className="break-words">{t('taskBoard.doing', { text: task.progress.doing })}</p>
      {task.progress.why && <p className="break-words text-text-secondary">{t('taskBoard.why', { text: task.progress.why })}</p>}
    </div>}
    <p className="text-xs text-text-secondary">{meta}</p>
    {task.modelNotice && <p data-task-model-notice className="break-words text-xs text-state-warning-fg">{task.modelNotice}</p>}
    {task.error &&<p role="alert" className="break-words text-xs text-state-error-fg">{task.error}</p>}
    {(task.status === 'uncertain' || task.result?.inspectionRequired) && <p role="alert" className="text-xs text-state-warning-fg">{t('delegation.inspection')}</p>}
    {live && <TaskPermission key={task.pendingPermission?.requestId ?? task.taskId} task={task} />}
    <div className="flex flex-wrap gap-1.5">
      <button type="button" className={button} aria-label={t('taskBoard.openTask', { title: task.title })} onClick={() => navigateToSession(task.childSessionId, workingDirectory ?? undefined)}>{t('taskBoard.open')}</button>
      {live && !isNativeTaskTerminal(task.status) && <button type="button" className={button} disabled={!native?.connected || task.status === 'stopping'}
        aria-label={t('taskBoard.stopTask', { title: task.title })}
        onClick={() => { setError(''); void native?.cancel(task).catch(reason => setError(String(reason instanceof Error ? reason.message : reason))); }}>{t('taskBoard.stop')}</button>}
      {task.result && <button type="button" className={button} onClick={onDetails}>{t('taskBoard.report')}</button>}
    </div>
    {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
    {changed > 0 && <TaskChangedFiles task={task} count={changed} />}
    <details>
      <summary className="cursor-pointer text-xs text-text-secondary">{t('taskBoard.details')}</summary>
      <div className="mt-1"><TaskSummary task={task} now={now} alerts={false} /></div>
    </details>
  </article>;
}

/**
 * The chat's last merge of task results: which tasks went in, what the lead agent still has to
 * resolve in the merge worktree, and which tasks could not be merged. Read-only, as the record says.
 */
export function MergeCard({ merge }: { merge: NativeTaskMerge }) {
  const { t } = useTranslation('chat');
  const applied = merge.state === 'applied';
  return <section data-merge-card={merge.mergeId} aria-label={t('taskBoard.merge.title')} className="space-y-2 rounded-lg border border-border-default bg-surface-base p-3">
    <div className="flex flex-wrap items-center gap-1.5">
      <h3 className="text-sm font-semibold">{t('taskBoard.merge.title')}</h3>
      <span className={`rounded border px-1.5 py-0.5 text-2xs ${applied ? STATUS_CLASS.done : merge.conflicts.length ? STATUS_CLASS.waiting : STATUS_CLASS.running}`}>
        {t(applied ? 'taskBoard.merge.applied' : merge.conflicts.length ? 'taskBoard.merge.conflicted' : 'taskBoard.merge.open')}</span>
    </div>
    <p className="text-xs text-text-secondary">{t(applied ? 'taskBoard.merge.appliedNote' : 'taskBoard.merge.openNote')}</p>
    <ul className="space-y-0.5 text-xs">
      {merge.tasks.map(task => <li key={task.taskId} className="break-words" dir="auto">{task.title || task.taskId}</li>)}
    </ul>
    {merge.conflicts.length > 0 && <div className="space-y-0.5 text-xs">
      <p className="font-medium text-state-warning-fg">{t('taskBoard.merge.conflicts')}</p>
      <ul className="space-y-0.5">
        {merge.conflicts.map((conflict, index) => <li key={`${conflict.taskId}:${conflict.path}:${index}`} className="break-words">
          <span className="break-all font-mono" dir="ltr">{conflict.path}</span>
          {' · '}{conflict.markers ? t('taskBoard.merge.markers') : conflict.reason}
        </li>)}
      </ul>
    </div>}
    {merge.skipped.length > 0 && <div className="space-y-0.5 text-xs">
      <p className="font-medium text-state-error-fg">{t('taskBoard.merge.skipped')}</p>
      <ul className="space-y-0.5">
        {merge.skipped.map(row => <li key={row.taskId} className="break-words"><span dir="auto">{merge.tasks.find(task => task.taskId === row.taskId)?.title ?? row.taskId}</span>{' · '}{row.reason}</li>)}
      </ul>
    </div>}
    {!applied && <p className="text-xs text-text-secondary">{t('taskBoard.merge.worktree')}: <span className="break-all font-mono" dir="ltr" title={merge.tree}>{merge.tree}</span></p>}
  </section>;
}

function GroupSummary({ group, goal, live }: { group: NativeTaskGroup; goal?: NativeGoal; live: boolean }) {
  const native = useNativeTasks();
  const { t } = useTranslation('chat');
  const [error, setError] = useState('');
  const [stopping, setStopping] = useState(false);
  const now = useNow(live && ['running', 'waiting', 'stopping'].includes(group.status));
  const done = group.tasks.filter(task => isNativeTaskTerminal(task.status)).length;
  // Ended is not completed: a run whose tasks all failed must not read as only "done".
  const notCompleted = group.tasks.filter(task => isNativeTaskTerminal(task.status) && task.status !== 'completed').length;
  const queued = group.tasks.filter(task => task.status === 'queued').length;
  const running = group.tasks.length - done - queued;
  const usage = group.totalUsage ?? group.childUsage;
  const stoppable = live ? group.tasks.filter(task => !isNativeTaskTerminal(task.status) && task.status !== 'stopping') : [];
  const stopAll = async () => {
    setStopping(true); setError('');
    try {
      for (const task of stoppable) await native?.cancel(task);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setStopping(false); }
  };
  return <section aria-label={t('taskBoard.summary')} className="space-y-1.5 border-b border-border-subtle pb-3">
    {goal?.objective && <p className="break-words text-sm"><span className="text-text-secondary">{t('taskBoard.goal')}: </span>{goal.objective}</p>}
    <p className="text-sm font-medium">{t('taskBoard.progress', { done, total: group.tasks.length })}</p>
    {notCompleted > 0 && <p className="text-xs text-state-error-fg">{t('taskBoard.notCompleted', { value: notCompleted })}</p>}
    <p className="text-xs text-text-secondary">{t('taskBoard.concurrency', { running, queued })}</p>
    <p className="text-xs text-text-secondary">{group.status === 'waiting' ? t('delegation.waitingParent') : t(`delegation.groupStatus.${group.status}`)}</p>
    <p className="text-xs text-text-secondary">{t('taskBoard.requests', { value: usage.requests })} · {t('taskBoard.tokens', { value: compact(usage.knownPromptTokens + usage.knownCompletionTokens) })}</p>
    {stoppable.length > 0 && <button type="button" className={`${button} border-state-error-fg text-state-error-fg`} disabled={!native?.connected || stopping} onClick={() => { void stopAll(); }}>{t('taskBoard.stopAll')}</button>}
    {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
    <details>
      <summary className="cursor-pointer text-xs text-text-secondary">{t('taskBoard.budgets')}</summary>
      <div className="mt-1 space-y-1 text-xs">
        <p>{t('delegation.groupBudget', { requests: group.consumed.childRequests, tools: group.consumed.childToolCalls })}</p>
        <p>{t('delegation.parentBudget', { requests: group.parentUsage.requests })}</p>
        <p>{t('delegation.groupContextBytes', { used: group.consumed.childContextJsonBytes, limit: limitText(group.limits.maxChildContextJsonBytes) })}</p>
        {group.deadlineAt && <p>{t('delegation.groupDeadline')}: <time dateTime={group.deadlineAt}>{new Date(group.deadlineAt).toLocaleString(i18n.language)}</time>{['running', 'waiting', 'stopping'].includes(group.status) ? ` · ${t('delegation.remaining', { seconds: Math.max(0, Math.ceil((Date.parse(group.deadlineAt) - now) / 1000)) })}` : ''}</p>}
        <NativeUsage usage={group.parentUsage} label={t('delegation.parentUsage')} />
        <NativeUsage usage={group.childUsage} label={t('delegation.childrenUsage')} />
        {group.totalUsage ? <NativeUsage usage={group.totalUsage} label={t('delegation.totalUsage')} />
          : <p className="text-xs text-text-secondary">{t('delegation.totalUsageUnavailable')}</p>}
      </div>
    </details>
  </section>;
}

interface Props {
  /** The user closes the board (the X, or Escape inside it). */
  onClose: () => void;
  /** The chat's `/goal`, shown at the top while it has one. */
  goal?: NativeGoal;
  width?: number;
  onWidth?: (width: number) => void;
  /** Beside the chat (true) or over it in a narrow window (false). */
  docked?: boolean;
  /** Where the board starts: below the top bar. */
  top?: number;
  /** Set in a child chat: its board is in the lead agent's chat. */
  leadChat?: { rootSessionId: string } | null;
}

/**
 * The task board: one card per delegated task of the open chat, on the inline end of the chat.
 * Not modal: the chat stays usable beside it. It reads only what NativeTasksContext and the task
 * journals already hold; approvals are the same ApprovalPanel as everywhere.
 */
export function TaskBoard({ onClose, goal, width = 360, onWidth, docked = true, top = 0, leadChat = null }: Props) {
  const native = useNativeTasks();
  const { t } = useTranslation('chat');
  const { navigateToSession, workingDirectory } = useSessionContext();
  const [selected, setSelected] = useState<string | null>(null);
  const runs = useNativeTaskRuns(native?.group ?? null);
  const inspectionRunId = native?.inspectionRunId ?? null;
  const historical = useHistoricalNativeTaskGroup(inspectionRunId);
  const group = inspectionRunId ? historical.group : native?.group ?? null;
  const live = !inspectionRunId;
  // An open merge stays on the board until it is brought in; a brought-in one only beside its run.
  const merge = native?.merge && (native.merge.state === 'open' || native.merge.runId === native.group?.rootRunId) ? native.merge : null;
  const now = useNow((native?.runningCount ?? 0) > 0);
  const task = group?.tasks.find(row => row.taskId === selected);
  const root = useRef<HTMLElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const drag = useRef<{ pointerId: number; startX: number; startWidth: number; rtl: boolean } | null>(null);
  useEffect(() => { setSelected(null); }, [inspectionRunId]);
  useFocusAfterClosing(root);
  useEffect(() => {
    // Asked for by hand, now or while it is already open (a link to the subtasks).
    const takeFocus = () => { if (takeBoardFocusRequest()) heading.current?.focus(); };
    takeFocus();
    return subscribeBoard(takeFocus);
  }, []);
  useCloseOnEscape(root, onClose);
  const resize = (next: number, persist: boolean) => {
    const value = clampBoardWidth(next);
    onWidth?.(value);
    if (persist) persistBoardWidth(value);
  };
  const isRtl = (element: Element) => getComputedStyle(element.parentElement ?? element).direction === 'rtl';
  // The handle is on the board's inline-start edge, so moving it toward the chat widens the board.
  const moved = (state: NonNullable<typeof drag.current>, x: number) => state.startWidth + (state.rtl ? x - state.startX : state.startX - x);
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    drag.current = { pointerId: event.pointerId, startX: event.clientX, startWidth: width, rtl: isRtl(event.currentTarget) };
    event.currentTarget.setPointerCapture?.(event.pointerId);
    event.preventDefault();
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (state?.pointerId === event.pointerId) resize(moved(state, event.clientX), false);
  };
  const onPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (!state) return;
    resize(moved(state, event.clientX), true);
    drag.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
  };
  const onResizeKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = event.shiftKey ? 32 : 8;
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      // Toward the chat widens: left in a left-to-right window, right in a right-to-left one.
      const grow = (event.key === 'ArrowLeft') !== isRtl(event.currentTarget);
      resize(width + (grow ? step : -step), true);
      event.preventDefault();
    } else if (event.key === 'Home' || event.key === 'End') {
      resize(event.key === 'Home' ? BOARD_MIN_PX : BOARD_MAX_PX, true);
      event.preventDefault();
    }
  };
  return <aside ref={root} data-task-board aria-labelledby="task-board-title"
    className={`absolute bottom-0 end-0 z-20 flex flex-col border-s border-border-default bg-surface-raised text-text-primary ${docked ? '' : 'shadow-xl'}`}
    style={{ top, width: docked ? width : `min(${width}px, 100%)` }}>
    <div role="separator" aria-orientation="vertical" aria-label={t('taskBoard.resize')} aria-valuenow={width} aria-valuemin={BOARD_MIN_PX} aria-valuemax={BOARD_MAX_PX}
      tabIndex={0} title={t('taskBoard.resize')} onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onPointerCancel={onPointerUp} onKeyDown={onResizeKey}
      className="absolute inset-y-0 start-[-3px] z-10 w-[6px] cursor-col-resize touch-none hover:bg-border-focus/30 focus-visible:bg-border-focus/40 focus-visible:outline-none" />
    <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border-subtle px-4 py-2.5">
      <h2 id="task-board-title" ref={heading} tabIndex={-1} className="text-sm font-semibold focus:outline-none">{t('taskBoard.title')}</h2>
      <button type="button" onClick={onClose} aria-label={t('taskBoard.close')} title={t('taskBoard.close')} className="rounded p-1 text-text-secondary hover:bg-surface-overlay focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"><XMarkIcon className="h-4 w-4" /></button>
    </div>
    <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4">
      {leadChat ? <>
        <p className="text-sm text-text-secondary">{t('taskBoard.childNote')}</p>
        <button type="button" className={button} onClick={() => navigateToSession(leadChat.rootSessionId, workingDirectory ?? undefined)}>{t('taskBoard.backToLead')}</button>
      </> : <>
        {runs.length > 1 && <label className="block space-y-1 text-xs text-text-secondary"><span>{t('delegation.taskRuns')}</span>
          <Select className="w-full" ariaLabel={t('delegation.taskRuns')} value={inspectionRunId ?? ''} onChange={value => native?.inspectRun(value || null)}
            options={[
              { value: '', label: t('delegation.currentRun') },
              ...runs.filter(run => run.runId !== native?.group?.rootRunId).map(run => ({ value: run.runId, label: t('delegation.historicalRun', { id: run.runId.slice(0, 8), count: run.count, date: run.createdAt ? new Date(run.createdAt).toLocaleString(i18n.language) : '' }) })),
            ]} />
        </label>}
        {inspectionRunId && <>
          <p className="text-xs text-text-secondary">{t('delegation.historicalReadOnly')}</p>
          {!!native?.pending.length && <button type="button" className={`${button} border-state-pending-border bg-state-pending-bg`} onClick={() => native.inspectRun(null)}>{t('delegation.reviewCurrentRequests', { count: native.pending.length })}</button>}
        </>}
        {(historical.error || native?.error) && <p role="alert" className="text-sm text-state-error-fg">{historical.error || native?.error}</p>}
        {historical.loading ? <p role="status">{t('delegation.loading')}</p> : !group ? <p className="text-sm text-text-secondary">{t('taskBoard.empty')}</p> : <>
          <GroupSummary group={group} goal={goal} live={live} />
          {group.tasks.map(row => <TaskCard key={row.taskId} task={row} now={now} live={live} onDetails={() => setSelected(row.taskId)} />)}
        </>}
        {live && merge && <MergeCard merge={merge} />}
        <details>
          <summary className="cursor-pointer text-xs text-text-secondary">{t('taskBoard.about')}</summary>
          <div className="mt-1 space-y-1 text-xs text-text-secondary">
            <p>{t('delegation.lifecycle')}</p>
            <p>{t('delegation.workspacePolicy')}</p>
            <p>{t('delegation.deadlineHint')}</p>
          </div>
        </details>
      </>}
    </div>
    {task && <NativeTaskDetailDialog key={`${task.rootRunId}:${task.taskId}`} task={task} onClose={() => setSelected(null)} />}
  </aside>;
}

/**
 * A board closed with the focus in it (its X, Escape) gives it back to what had it before, or to a
 * card that waits or the message box: the button that opened it goes away with the board of a chat
 * without subtasks.
 */
function useFocusAfterClosing(root: RefObject<HTMLElement | null>) {
  const { takeKeyboard } = useChatInputFocus();
  const [before] = useState(() => document.activeElement);
  const held = useRef(false);
  useLayoutEffect(() => {
    const board = root.current;
    return () => { held.current = !!board?.contains(document.activeElement); };
  }, [root]);
  useEffect(() => {
    const board = root.current;
    // Once the board and what goes with it are gone from the page.
    return () => {
      if (!held.current || board?.isConnected) return;
      if (before instanceof HTMLElement && before !== document.body && before.isConnected) before.focus();
      else takeKeyboard();
    };
  }, [root, before, takeKeyboard]);
}

/**
 * Escape closes the board while focus is inside it and nothing above it (a task's details, a
 * menu) takes the key first. Escape anywhere else stays with whatever has focus.
 */
function useCloseOnEscape(root: RefObject<HTMLElement | null>, onClose: () => void) {
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const handler = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || topLayerDepth() > 0) return;
      if (!root.current?.contains(document.activeElement)) return;
      event.preventDefault();
      close.current();
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [root]);
}
