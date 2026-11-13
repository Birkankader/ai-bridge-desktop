import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useSessionParentState } from '@/hooks/useSessionParent';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeTurnList, type NativeTurnTrace } from '@/shared';
import { ConversationDialog } from './ConversationDialog';
import { makeTurnFormat, OriginalRecords, TurnStepRow, type TurnFormat, type TurnScope } from './NativeTurnInspectorSteps';

const buttonClass = 'rounded-md border border-border-default px-3 py-1.5 text-sm disabled:opacity-50';

/** A refusal can come as an error or as an answer that carries one; both are shown the same way. */
function checked<T>(response: T): T {
  const value = response as T & { error?: string };
  if (value?.error) throw new Error(value.error);
  return response;
}

/**
 * One turn of a built-in chat as an ordered list: each model request, tool call and other step, with the
 * time each took and the tokens they used (doc 144). Read from the chat's journal when it opens and when
 * Refresh is pressed; it does not update while a turn runs. Every row opens its own original records.
 */
export function NativeTurnInspectorDialog({ onClose }: { onClose: () => void }) {
  const { currentSessionId, workingDirectory } = useSessionContext();
  const { t } = useTranslation('chat');
  return (
    <ConversationDialog title={t('turnInspector.title')} onClose={onClose}>
      {currentSessionId && workingDirectory
        ? <InspectorContent key={`${currentSessionId}:${workingDirectory}`} sessionId={currentSessionId} workingDir={workingDirectory} />
        : <p className="p-4 text-sm text-text-secondary">{t('turnInspector.noSession')}</p>}
    </ConversationDialog>
  );
}

function InspectorContent({ sessionId, workingDir }: { sessionId: string; workingDir: string }) {
  const { t, i18n } = useTranslation('chat');
  const { send } = useBridgeContext();
  // A child chat is asked about with the exact task that owns it, as its checkpoints are.
  // The first request waits for the answer: sent without the task, a child's would be refused.
  const { parent, settled } = useSessionParentState(sessionId, workingDir);
  const scope = useMemo<TurnScope>(() => ({
    sessionId,
    workingDir,
    ...(parent ? { nativeTask: { rootSessionId: parent.rootSessionId, rootRunId: parent.rootRunId, taskId: parent.taskId } } : {}),
  }), [sessionId, workingDir, parent]);
  const format = useMemo<TurnFormat>(() => makeTurnFormat(t as unknown as TurnFormat['t'], i18n.language), [t, i18n.language]);
  const [list, setList] = useState<NativeTurnList | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [trace, setTrace] = useState<NativeTurnTrace | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState('');
  const alive = useRef(true);
  const generation = useRef(0);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);

  /** Read the turn list, then the turn: the one that was selected if it is still there, else the newest. */
  const load = useCallback(async (keep: number | null) => {
    const request = ++generation.current;
    const current = () => alive.current && request === generation.current;
    setBusy(true); setError('');
    try {
      const turns = checked(await send<NativeTurnList>(MessageType.GET_NATIVE_TURNS, scope));
      if (!current()) return;
      setList(turns);
      const seq = turns.turns.find((turn) => turn.seq === keep)?.seq ?? turns.turns[0]?.seq ?? null;
      setSelected(seq);
      if (seq === null) { setTrace(null); return; }
      const answer = checked(await send<NativeTurnTrace>(MessageType.GET_NATIVE_TURN_TRACE, { ...scope, turnSeq: seq }));
      if (current()) setTrace(answer);
    } catch (caught) {
      if (current()) { setTrace(null); setError(caught instanceof Error ? caught.message : String(caught)); }
    } finally {
      if (current()) setBusy(false);
    }
  }, [send, scope]);
  useEffect(() => { if (settled) void load(null); }, [load, settled]);

  const choose = async (seq: number) => {
    const request = ++generation.current;
    const current = () => alive.current && request === generation.current;
    // The previous turn's trace is dropped so the list never describes a turn the picker no longer names.
    setSelected(seq); setTrace(null); setBusy(true); setError('');
    try {
      const answer = checked(await send<NativeTurnTrace>(MessageType.GET_NATIVE_TURN_TRACE, { ...scope, turnSeq: seq }));
      if (current()) setTrace(answer);
    } catch (caught) {
      if (current()) { setTrace(null); setError(caught instanceof Error ? caught.message : String(caught)); }
    } finally {
      if (current()) setBusy(false);
    }
  };

  const clock = (timestamp: string) => {
    try {
      return new Date(timestamp).toLocaleTimeString(i18n.language, { hour: '2-digit', minute: '2-digit' });
    } catch {
      return timestamp;
    }
  };
  const turns = list?.turns ?? [];
  const omitted = list?.turnsOmitted ?? 0;
  return (
    <div className="space-y-3 overflow-auto p-4" aria-busy={busy}>
      <p className="text-xs text-text-tertiary">{t('turnInspector.hint')}</p>
      <div className="flex items-center gap-2">
        <label className="sr-only" htmlFor="turn-inspector-turn">{t('turnInspector.pickerLabel')}</label>
        <select
          id="turn-inspector-turn"
          className="min-w-0 flex-1 rounded-md border border-border-control bg-surface-raised px-2 py-1.5 text-sm"
          value={selected ?? ''}
          disabled={!turns.length}
          onChange={(event) => void choose(Number(event.target.value))}
        >
          {turns.map((turn, index) => (
            <option key={turn.seq} value={turn.seq}>
              {t('turnInspector.turn', { number: omitted + turns.length - index, time: clock(turn.timestamp), preview: turn.preview })}
            </option>
          ))}
        </select>
        <button type="button" className={buttonClass} disabled={busy} onClick={() => void load(selected)}>{t('turnInspector.refresh')}</button>
      </div>
      {omitted > 0 && <p className="text-xs text-text-secondary">{t('turnInspector.turnsOmitted', { count: turns.length })}</p>}
      {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
      {busy && !trace && !error && <p className="text-sm text-text-secondary">{t('turnInspector.loading')}</p>}
      {!busy && !error && list && !turns.length && <p className="text-sm text-text-secondary">{t('turnInspector.empty')}</p>}
      {trace && selected !== null && <TraceView trace={trace} scope={scope} format={format} />}
    </div>
  );
}

function TraceView({ trace, scope, format }: { trace: NativeTurnTrace; scope: TurnScope; format: TurnFormat }) {
  const { t, number, duration } = format;
  const { turn } = trace;
  const totals = turn.totals;
  const parts = [
    turn.durationMs !== null ? duration(turn.durationMs) : '',
    t('turnInspector.summary.requests', { count: totals.requests }) + (totals.retries ? ` (${t('turnInspector.summary.retries', { count: totals.retries })})` : ''),
    totals.cacheReported
      ? t('turnInspector.summary.tokens', { prompt: number(totals.promptTokens), cached: number(totals.cachedTokens), completion: number(totals.completionTokens) })
      : t('turnInspector.summary.tokensNoCache', { prompt: number(totals.promptTokens), completion: number(totals.completionTokens) }),
    totals.toolCalls ? t('turnInspector.summary.tools', { count: totals.toolCalls }) : '',
    totals.toolErrors ? t('turnInspector.summary.errors', { count: totals.toolErrors }) : '',
    totals.notStarted ? t('turnInspector.summary.notStarted', { count: totals.notStarted }) : '',
    totals.approvalWaitMs ? t('turnInspector.summary.approvalWait', { duration: duration(totals.approvalWaitMs) }) : '',
  ].filter(Boolean);
  const failed = turn.status === 'failed';
  const recordSeqs = turn.endSeq === null ? [turn.seq] : [turn.seq, turn.endSeq];
  return (
    <div className="space-y-2">
      <div className="rounded-lg border border-border-default p-3">
        <p className={`m-0 text-sm font-medium ${failed ? 'text-state-error-fg' : ''}`}>{t(`turnInspector.status.${turn.status}`, { defaultValue: t('turnInspector.status.unknown') })}</p>
        <p className="m-0 mt-1 text-xs text-text-secondary">{parts.join(' · ')}</p>
        {/* The status, the end and the length come from the turn's own first and last records. */}
        <OriginalRecords key={recordSeqs.join(',')} seqs={recordSeqs} turnSeq={turn.seq} scope={scope} />
      </div>
      <ol aria-label={t('turnInspector.stepsLabel')} className="m-0 list-none space-y-2 p-0">
        {trace.steps.map((step) => (
          <TurnStepRow key={`${step.kind}:${step.seqs[0]}`} step={step} turnSeq={turn.seq} turnMs={turn.durationMs} scope={scope} format={format} />
        ))}
      </ol>
      {trace.stepsOmitted > 0 && <p className="text-xs text-text-secondary">{t('turnInspector.stepsOmitted', { count: trace.stepsOmitted })}</p>}
      {trace.truncated && <p role="note" className="text-xs text-state-warning-fg">{t('turnInspector.truncated')}</p>}
    </div>
  );
}
