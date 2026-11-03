import { useEffect, useRef, useState } from 'react';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useWorkflowState } from '@/contexts/WorkflowStateContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { isNativeTaskTerminal, MessageType, type NativeTask, type NativeTaskDetail, type NativeTaskUsage } from '@/shared';
import { useNow } from '@/hooks/useNow';
import { ConversationDialog } from '@/components/ConversationTools/ConversationDialog';
import { NativeCheckpointsDialog } from '@/components/ConversationTools/NativeCheckpointsDialog';
import { NativePermissionPreview } from '../PermissionBanner/NativePermissionPreview';
import { CommandApprovalExtras } from '../PermissionBanner/CommandApprovalExtras';
import { ApprovalPanel } from '../ApprovalPanel';
import { projectNativeHistory } from '@/hooks/chatStream/nativeProjection';
import { getTextContent } from '@/types';
import { NativeSafetyNotices } from '../NativeMcpNotices';
import { useHistoricalNativeTaskGroup, useNativeTaskRuns } from './useNativeTaskRuns';
import { NativeTaskChanges } from './NativeTaskChanges';

const button = 'rounded border border-border-default px-3 py-1.5 text-xs hover:bg-surface-hover disabled:opacity-50';
export function NativeUsage({ usage, label }: { usage: NativeTaskUsage; label: string }) {
  const { t } = useTranslation('chat');
  return <p className="text-xs text-text-secondary">{label}: {t('delegation.usage', { requests: usage.requests, prompt: usage.knownPromptTokens, completion: usage.knownCompletionTokens })}
    {(usage.unknownPromptRequests > 0 || usage.unknownCompletionRequests > 0) && <span className="text-state-warning-fg"> · {t('delegation.incompleteUsage', { prompt: usage.unknownPromptRequests, completion: usage.unknownCompletionRequests })}</span>}</p>;
}

function TaskPermission({ task }: { task: NativeTask }) {
  const native = useNativeTasks();
  const { t } = useTranslation('chat');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [network, setNetwork] = useState(false);
  const inFlight = useRef(false);
  const permission = native?.pending.find(row => row.taskId === task.taskId)?.pendingPermission;
  if (!permission) return null;
  const answer = async (approved: boolean, session = false) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true); setError('');
    try { await native?.answer(task, approved, network, session); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { inFlight.current = false; setBusy(false); }
  };
  return <ApprovalPanel title={`${task.title} · ${permission.name}`} busy={busy} error={error} showCancelHint={false}
    preview={<><NativePermissionPreview preview={permission.preview} workingDirectory={task.workspace?.path}
      networkAllowed={network} showSafetyWarning={false} />{task.workspace && <p className="break-all text-xs text-text-secondary">{t('delegation.permissionWorktree', { path: task.workspace.path, source: task.workspace.sourceCwd })} {t('delegation.notSandbox')}</p>}</>}
    beforeOptions={<CommandApprovalExtras preview={permission.preview} networkAllowed={network} onNetworkChange={setNetwork} />}
    options={[{ key: '1', label: t('native.allowOnce') }, { key: '2', label: t('native.allowForTask') }, { key: '3', label: t('native.deny') }]}
    onOptionSelect={index => { void answer(index < 2, index === 1); }} onCancel={() => { void answer(false); }} />;
}

/** A task's limit as a reader wants it: a task nobody limited carries the largest number there is. */
function limitText(limit: number): string {
  return limit >= Number.MAX_SAFE_INTEGER ? '∞' : String(limit);
}

function TaskSummary({ task, now }: { task: NativeTask; now: number }) {
  const { t } = useTranslation('chat');
  const remaining = task.deadlineAt ? Math.max(0, Math.ceil((Date.parse(task.deadlineAt) - now) / 1000)) : 0;
  return <div className="space-y-1 text-xs text-text-secondary">
    <p>{t(`delegation.status.${task.status}`)} · {t(task.workspace ? 'delegation.isolatedWorktree' : task.readOnly ? 'delegation.readOnlyInPlace' : 'delegation.legacySharedWorkspace')}{task.readOnly ? ` · ${t('delegation.readOnly')}` : ''}</p>
    <p>{t('delegation.budget', { requests: task.consumed.requests, maxRequests: limitText(task.limits.maxRequests), tools: task.consumed.toolCalls, maxTools: limitText(task.limits.maxToolCalls) })}</p>
    <p>{t('delegation.contextBytes', { used: task.consumed.contextJsonBytes, limit: task.limits.maxContextJsonBytes })}</p>
    <p>{t('delegation.parent', { id: task.parentSessionId })}</p>
    {task.deadlineAt && <p>{t('delegation.deadline')}: <time dateTime={task.deadlineAt}>{new Date(task.deadlineAt).toLocaleString()}</time>{!isNativeTaskTerminal(task.status) ? ` · ${t('delegation.remaining', { seconds: remaining })}` : ''}</p>}
    <NativeUsage usage={task.usage} label={t('delegation.childUsage')} />
    {task.error && <p role="alert" className="text-state-error-fg">{task.error}</p>}
    {(task.status === 'uncertain' || task.result?.inspectionRequired) && <p role="alert" className="text-state-warning-fg">{t('delegation.inspection')}</p>}
  </div>;
}

/** Inline root card and persistent composer action share the same live state. */
export function NativeDelegationCard() {
  const native = useNativeTasks();
  const { openPanel } = useWorkflowState();
  const { t } = useTranslation('chat');
  const runs = useNativeTaskRuns(native?.group ?? null);
  if (!native || (!native.group && !runs.length)) return null;
  return <section className="mx-4 my-3 rounded-lg border border-border-default p-3 text-sm">
    {native.group && <>
      <button type="button" onClick={() => { native.inspectRun(null); openPanel(); }} className="font-semibold text-text-link">{t('delegation.title')} · {native.group.tasks.length}</button>
      <p className="mt-1 text-xs text-text-secondary">{native.group.status === 'waiting' ? t('delegation.waitingParent') : t(`delegation.groupStatus.${native.group.status}`)}</p>
      <p className="text-xs text-text-secondary">{t('delegation.groupBudget', { requests: native.group.consumed.childRequests, tools: native.group.consumed.childToolCalls })}</p>
    </>}
    {runs.filter(run => run.runId !== native.group?.rootRunId).map(run => <button type="button" key={run.runId} onClick={() => { native.inspectRun(run.runId); openPanel(); }} className="mt-2 block text-start text-xs text-text-link underline">
      {t('delegation.historicalRun', { id: run.runId.slice(0, 8), count: run.count, date: run.createdAt ? new Date(run.createdAt).toLocaleString() : '' })}
    </button>)}
  </section>;
}

export function NativeChildRequests() {
  const native = useNativeTasks();
  const { openPanel } = useWorkflowState();
  const { t } = useTranslation('chat');
  if (!native?.pending.length) return null;
  return <div role="status" className="mx-auto max-w-column px-4 py-2"><button type="button" className="w-full rounded-lg border border-state-pending-border bg-state-pending-bg px-3 py-2 text-start text-sm font-medium" onClick={() => { native.inspectRun(null); openPanel(); }}>
    {t('delegation.reviewRequests', { count: native.pending.length })}
  </button></div>;
}

export function NativeTasksPanel({ onClose }: { onClose: () => void }) {
  const native = useNativeTasks();
  const { t } = useTranslation('chat');
  const [selected, setSelected] = useState<string | null>(null);
  const [error, setError] = useState('');
  const now = useNow((native?.runningCount ?? 0) > 0);
  const runs = useNativeTaskRuns(native?.group ?? null);
  const inspectionRunId = native?.inspectionRunId ?? null;
  const historical = useHistoricalNativeTaskGroup(inspectionRunId);
  const group = inspectionRunId ? historical.group : native?.group;
  const task = group?.tasks.find(row => row.taskId === selected);
  useEffect(() => { setSelected(null); setError(''); }, [inspectionRunId]);
  return <ConversationDialog title={t('backgroundTasks.title')} onClose={onClose} sidePanel>
    <div className="space-y-4 overflow-y-auto p-4">
      <p className="text-xs text-text-secondary">{t('delegation.lifecycle')}</p>
      <p className="text-xs text-text-secondary">{t('delegation.workspacePolicy')}</p>
      <p className="text-xs text-text-secondary">{t('delegation.deadlineHint')}</p>
      {runs.length > 1 && <label className="block space-y-1 text-xs text-text-secondary"><span>{t('delegation.taskRuns')}</span>
        <select className="w-full rounded border border-border-default bg-surface-base p-2" value={inspectionRunId ?? ''} onChange={event => native?.inspectRun(event.target.value || null)}>
          <option value="">{t('delegation.currentRun')}</option>
          {runs.filter(run => run.runId !== native?.group?.rootRunId).map(run => <option key={run.runId} value={run.runId}>{t('delegation.historicalRun', { id: run.runId.slice(0, 8), count: run.count, date: run.createdAt ? new Date(run.createdAt).toLocaleString() : '' })}</option>)}
        </select>
      </label>}
      {inspectionRunId && <>
        <p className="text-xs text-text-secondary">{t('delegation.historicalReadOnly')}</p>
        {!!native?.pending.length && <button type="button" className={`${button} border-state-pending-border bg-state-pending-bg`} onClick={() => native.inspectRun(null)}>{t('delegation.reviewCurrentRequests', { count: native.pending.length })}</button>}
      </>}
      {(error || historical.error || native?.error) && <p role="alert" className="text-sm text-state-error-fg">{error || historical.error || native?.error}</p>}
      {historical.loading ? <p role="status">{t('delegation.loading')}</p> : !group ? <p>{t('backgroundTasks.empty')}</p> : <>
        <p className="text-sm">{group.status === 'waiting' ? t('delegation.waitingParent') : t(`delegation.groupStatus.${group.status}`)}</p>
        <p className="text-xs">{t('delegation.groupBudget', { requests: group.consumed.childRequests, tools: group.consumed.childToolCalls })}</p>
        <p className="text-xs">{t('delegation.parentBudget', { requests: group.parentUsage.requests })}</p>
        <p className="text-xs">{t('delegation.groupContextBytes', { used: group.consumed.childContextJsonBytes, limit: limitText(group.limits.maxChildContextJsonBytes) })}</p>
        {group.deadlineAt && <p className="text-xs">{t('delegation.groupDeadline')}: <time dateTime={group.deadlineAt}>{new Date(group.deadlineAt).toLocaleString()}</time>{['running', 'waiting', 'stopping'].includes(group.status) ? ` · ${t('delegation.remaining', { seconds: Math.max(0, Math.ceil((Date.parse(group.deadlineAt) - now) / 1000)) })}` : ''}</p>}
        <NativeUsage usage={group.parentUsage} label={t('delegation.parentUsage')} />
        <NativeUsage usage={group.childUsage} label={t('delegation.childrenUsage')} />
        {group.totalUsage ? <NativeUsage usage={group.totalUsage} label={t('delegation.totalUsage')} />
          : <p className="text-xs text-text-secondary">{t('delegation.totalUsageUnavailable')}</p>}
        {group.tasks.map(row => <article key={row.taskId} className="space-y-3 rounded-lg border border-border-default p-3">
          <div className="flex items-start justify-between gap-2"><button type="button" className="min-w-0 break-words text-start text-sm font-semibold text-text-link" onClick={() => setSelected(row.taskId)}>{row.title}</button>
            {!inspectionRunId && !isNativeTaskTerminal(row.status) && <button type="button" disabled={!native?.connected || row.status === 'stopping'} className={button} onClick={() => { void native?.cancel(row).catch(reason => setError(String(reason))); }}>{t('delegation.cancelChild')}</button>}</div>
          <TaskSummary task={row} now={now} />
          {!inspectionRunId && <TaskPermission key={row.pendingPermission?.requestId ?? row.taskId} task={row} />}
        </article>)}
      </>}
    </div>
    {task && <NativeTaskDetailDialog key={`${task.rootRunId}:${task.taskId}`} task={task} onClose={() => setSelected(null)} />}
  </ConversationDialog>;
}

function NativeTaskDetailDialog({ task, onClose }: { task: NativeTask; onClose: () => void }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const { workingDirectory } = useSessionContext();
  const [detail, setDetail] = useState<NativeTaskDetail | null>(null);
  const [error, setError] = useState('');
  const [checkpoints, setCheckpoints] = useState(false);
  const [result, setResult] = useState(task.result?.text ?? '');
  const [offset, setOffset] = useState(task.result?.nextOffset ?? null);
  const [loading, setLoading] = useState(false);
  const revision = useRef(0);
  const scope = { workingDir: workingDirectory!, rootSessionId: task.rootSessionId, rootRunId: task.rootRunId, taskId: task.taskId };
  useEffect(() => {
    let alive = true;
    const token = ++revision.current;
    void send<NativeTaskDetail>(MessageType.GET_NATIVE_TASK, { workingDir: workingDirectory, rootSessionId: task.rootSessionId, rootRunId: task.rootRunId, taskId: task.taskId }).then(response => {
      if (!alive || token !== revision.current || response.task.taskId !== task.taskId || response.task.rootRunId !== task.rootRunId) return;
      setDetail(response); setResult(response.task.result?.text ?? ''); setOffset(response.task.result?.nextOffset ?? null);
    }).catch(reason => { if (alive) setError(String(reason)); });
    return () => { alive = false; };
    // Refresh only the open detail when its lifecycle changes, never for every token/counter.
  }, [send, workingDirectory, task.taskId, task.rootRunId, task.rootSessionId, task.status, task.workspace?.state, task.result?.changes?.manifestSha256, task.result?.changes?.state]);
  const more = async () => {
    if (offset === null || loading) return;
    const token = revision.current; setLoading(true);
    try {
      const response = await send<NativeTaskDetail>(MessageType.GET_NATIVE_TASK, { ...scope, resultOffset: offset });
      if (token !== revision.current || !response.resultPage || response.task.taskId !== task.taskId) return;
      setResult(previous => previous + response.resultPage!.text); setOffset(response.resultPage.nextOffset);
    } catch (reason) { setError(String(reason)); }
    finally { setLoading(false); }
  };
  const transcript = detail ? projectNativeHistory(detail.engineEvents).filter(row => !row.nativeEvents) : [];
  return <ConversationDialog title={task.title} onClose={onClose}>
    <div className="space-y-4 overflow-y-auto p-4">
      {error && <p role="alert">{error}</p>}
      {!detail ? <p role="status">{t('delegation.loading')}</p> : <>
        <TaskSummary task={task} now={Date.now()} />
        <NativeSafetyNotices events={detail.engineEvents} />
        <details open><summary>{t('delegation.prompt')}</summary><pre className="whitespace-pre-wrap break-words text-xs">{detail.prompt}</pre></details>
        <details open><summary>{t('delegation.context')}</summary><pre className="whitespace-pre-wrap break-words text-xs">{detail.context}</pre></details>
        <details><summary>{t('delegation.provider')}</summary><pre className="whitespace-pre-wrap break-all text-xs">{JSON.stringify(detail.provider, null, 2)}</pre><pre className="whitespace-pre-wrap break-all text-xs">{JSON.stringify(detail.roots, null, 2)}</pre></details>
        <section aria-label={t('delegation.transcript')}><h3 className="text-sm font-semibold">{t('delegation.transcript')}</h3>{transcript.map(row => <pre key={row.uuid} className="my-2 whitespace-pre-wrap break-words rounded border border-border-subtle p-2 text-xs">{getTextContent(row)}</pre>)}</section>
        <details><summary>{t('native.records')}</summary><pre className="max-h-96 overflow-auto whitespace-pre-wrap break-all text-xs">{JSON.stringify(detail.engineEvents, null, 2)}</pre></details>
        <NativeTaskChanges key={`${task.rootRunId}:${task.taskId}:${detail.task.result?.changes?.manifestSha256 ?? task.result?.changes?.manifestSha256 ?? ''}`} task={task} detail={detail} scope={scope} />
        {task.result && <section aria-label={t('delegation.result')}><h3 className="text-sm font-semibold">{t('delegation.result')}</h3><pre className="whitespace-pre-wrap break-words text-xs">{result}</pre>
          <p className="text-xs">{task.result.totalBytes} bytes · SHA-256 {task.result.sha256}</p>
          {offset !== null && <button type="button" disabled={loading} className={button} onClick={() => { void more(); }}>{t('delegation.moreResult')}</button>}</section>}
        <p className="text-xs text-text-secondary">{t('delegation.checkpointScope')}</p>
        <button type="button" className={button} onClick={() => setCheckpoints(true)}>{t('delegation.checkpoints')}</button>
      </>}
    </div>
    {checkpoints && <NativeCheckpointsDialog onClose={() => setCheckpoints(false)} childScope={{ ...scope, sessionId: task.childSessionId }} />}
  </ConversationDialog>;
}
