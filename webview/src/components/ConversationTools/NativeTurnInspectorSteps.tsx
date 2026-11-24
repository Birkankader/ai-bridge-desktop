import { useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  type NativeTurnEventStep,
  type NativeTurnRecords,
  type NativeTurnRequestStep,
  type NativeTurnStep,
  type NativeTurnToolStep,
} from '@/shared';
import { readableSize } from '@/utils/displayPath';

/** Who a request is for: the chat, and for a child chat the task that owns it. */
export type TurnScope = {
  sessionId: string;
  workingDir: string;
  nativeTask?: { rootSessionId: string; rootRunId: string; taskId: string };
};

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** The numbers and words every row draws with, made once from the dialog's language. */
export interface TurnFormat {
  t: Translate;
  number: (value: number) => string;
  /** `850 ms`, `1.2 s`, `3 min 4 s`. */
  duration: (ms: number) => string;
  /** A byte count in plain words, the unit translated. */
  size: (bytes: number) => string;
}

export function makeTurnFormat(t: Translate, language: string): TurnFormat {
  const number = (value: number) => {
    try {
      return new Intl.NumberFormat(language).format(value);
    } catch {
      return String(value);
    }
  };
  const decimal = (value: number) => {
    try {
      return new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(value);
    } catch {
      return String(Math.round(value * 10) / 10);
    }
  };
  return {
    t,
    number,
    duration: (ms) => {
      if (ms < 1000) return t('turnInspector.duration.ms', { value: number(Math.round(ms)) });
      if (ms < 60_000) return t('turnInspector.duration.seconds', { value: decimal(ms / 1000) });
      const total = Math.round(ms / 1000);
      return t('turnInspector.duration.minutes', { minutes: number(Math.floor(total / 60)), seconds: number(total % 60) });
    },
    size: (bytes) => {
      const { value, unit } = readableSize(bytes, language);
      return t('compaction.sizeWithUnit', { value, unit: t(`compaction.unit.${unit}`) });
    },
  };
}

/** The thin bar: this step's share of the turn's time, never narrower than 2px so a quick step still shows. */
function ShareBar({ durationMs, turnMs }: { durationMs: number | null; turnMs: number | null }) {
  if (!durationMs || !turnMs) return null;
  const share = Math.min(1, durationMs / turnMs);
  return (
    <div aria-hidden="true" className="mt-1 h-1 w-full rounded bg-surface-hover">
      <div className="h-1 rounded bg-accent-primary" style={{ width: `${share * 100}%`, minWidth: '2px' }} />
    </div>
  );
}

/**
 * The journal records something was computed from, fetched once when opened and shown exactly as the journal
 * holds it. Callers key it by `seqs`: when a refresh gives a row other records, the old list goes with it.
 */
export function OriginalRecords({ seqs, turnSeq, scope }: { seqs: number[]; turnSeq: number; scope: TurnScope }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [open, setOpen] = useState(false);
  const [records, setRecords] = useState<unknown[] | null>(null);
  const [error, setError] = useState('');
  const toggle = async () => {
    const next = !open;
    setOpen(next);
    if (!next || records) return;
    setError('');
    try {
      const response = await send<NativeTurnRecords & { error?: string }>(MessageType.GET_NATIVE_TURN_RECORDS, { ...scope, turnSeq, seqs });
      if (response?.error) throw new Error(response.error);
      setRecords(response.records);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };
  return (
    <div className="mt-1">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => void toggle()}
        className="text-xs text-text-link underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        {t('turnInspector.records')}
      </button>
      {open && error && <p role="alert" className="mt-1 text-xs text-state-error-fg">{error}</p>}
      {open && !error && !records && <p className="mt-1 text-xs text-text-secondary">{t('turnInspector.recordsLoading')}</p>}
      {open && records && (
        <pre className="mt-1 max-h-72 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2 font-mono text-xs" dir="ltr">
          {JSON.stringify(records, null, 2)}
        </pre>
      )}
    </div>
  );
}

function RequestBody({ step, format }: { step: NativeTurnRequestStep; format: TurnFormat }) {
  const { t, number, duration, size } = format;
  const lines: string[] = [];
  if (step.messageCount !== null) {
    lines.push(t('turnInspector.requestSize', { count: step.messageCount, size: size(step.contextJsonBytes ?? 0) }));
  }
  if (step.firstTokenMs !== null) lines.push(t('turnInspector.firstToken', { duration: duration(step.firstTokenMs) }));
  if (step.retries.length) {
    lines.push(
      t('turnInspector.summary.retries', { count: step.retries.length }) + ': ' + step.retries.map((retry) => t('turnInspector.retryDetail', {
        what: retry.reason === 'shared'
          ? t('turnInspector.retryShared', { status: retry.status ?? 429 })
          : retry.status !== null && retry.status !== undefined ? t('turnInspector.retryHttp', { status: retry.status }) : t('turnInspector.retryConnection'),
        duration: duration((retry.delaySeconds ?? 0) * 1000),
      })).join('; '),
    );
  }
  const usage = step.usage;
  if (!usage) lines.push(t('turnInspector.noUsage'));
  else if (usage.cachedTokens === null) {
    lines.push(t('turnInspector.tokensNoCache', { prompt: number(usage.promptTokens ?? 0), completion: number(usage.completionTokens ?? 0) }));
  } else {
    lines.push(t('turnInspector.tokens', { prompt: number(usage.promptTokens ?? 0), cached: number(usage.cachedTokens), completion: number(usage.completionTokens ?? 0) }));
  }
  if (step.answer) {
    const parts = [
      step.answer.textChars ? t('turnInspector.answerText', { count: step.answer.textChars }) : '',
      step.answer.reasoningChars ? t('turnInspector.answerThinking', { count: step.answer.reasoningChars }) : '',
      step.answer.toolCalls ? t('turnInspector.summary.tools', { count: step.answer.toolCalls }) : '',
    ].filter(Boolean);
    lines.push(parts.length ? parts.join(' · ') : t('turnInspector.answerEmpty'));
  }
  return (
    <>
      {lines.map((line, index) => <p key={index} className="m-0 text-xs text-text-secondary">{line}</p>)}
      {step.outcome === 'error' && <p className="m-0 text-xs text-state-error-fg">{step.error ? t('turnInspector.outcome.error', { error: step.error }) : t('turnInspector.outcome.errorNoText')}</p>}
      {(step.outcome === 'cancelled' || step.outcome === 'running' || step.outcome === 'incomplete') && <p className="m-0 text-xs text-text-secondary">{t(`turnInspector.outcome.${step.outcome}`)}</p>}
    </>
  );
}

function ToolBody({ step, format }: { step: NativeTurnToolStep; format: TurnFormat }) {
  const { t, duration, size } = format;
  const permission = step.permission;
  const answer = permission?.cancelled ? t('turnInspector.approvalStopped') : t(permission?.approved ? 'turnInspector.approved' : 'turnInspector.declined');
  const failure = step.error ?? '';
  return (
    <>
      {permission && (
        <p className="m-0 text-xs text-text-secondary">
          {permission.waitMs === null || permission.resolvedSeq === null
            ? t('turnInspector.approvalPending')
            : t('turnInspector.approval', { duration: duration(permission.waitMs), answer })}
        </p>
      )}
      {step.resultBytes !== null && step.outcome !== 'not_started' && <p className="m-0 text-xs text-text-secondary">{t('turnInspector.result', { size: size(step.resultBytes) })}</p>}
      {step.outcome === 'not_started' && <p className="m-0 text-xs text-state-warning-fg">{failure ? t('turnInspector.toolNotRun', { error: failure }) : t('turnInspector.toolNotRunNoReason')}</p>}
      {step.outcome === 'error' && <p className="m-0 text-xs text-state-error-fg">{failure ? t('turnInspector.toolFailed', { error: failure }) : t('turnInspector.toolFailedNoReason')}</p>}
      {step.outcome === 'unknown' && <p className="m-0 text-xs text-state-warning-fg">{t('turnInspector.toolUnknown')}</p>}
      {step.outcome === 'no_result' && <p className="m-0 text-xs text-text-secondary">{t('turnInspector.toolNoResult')}</p>}
      {step.outcome === 'running' && <p className="m-0 text-xs text-text-secondary">{t('turnInspector.toolRunning')}</p>}
    </>
  );
}

/** One row of the ordered list: when it started, how long it took, what it was, and its original records. */
export function TurnStepRow({ step, turnSeq, turnMs, scope, format }: { step: NativeTurnStep; turnSeq: number; turnMs: number | null; scope: TurnScope; format: TurnFormat }) {
  const { t, duration } = format;
  let title: string;
  if (step.kind === 'request') {
    const purposeKey = `turnInspector.purpose.${step.purpose}`;
    const known = ['chat', 'compaction', 'goal_check', 'title'].includes(step.purpose);
    const purpose = known ? t(purposeKey) : t('turnInspector.purpose.other', { purpose: step.purpose });
    title = t('turnInspector.request', { purpose, model: step.model ?? '' });
  } else if (step.kind === 'tool') {
    title = step.name;
  } else {
    const { type, label } = step as NativeTurnEventStep;
    // A record type this screen has no words for is "Other step", never the record's own name.
    const event = t(`turnInspector.event.${type}`, { defaultValue: t('turnInspector.event.other') });
    // The core passes some labels as raw values (`filter`, `merge`); the ones it knows are put in words,
    // the rest of them (a model name, a task title, an error line) are shown as they are.
    const coded = type === 'auto_continue' || type === 'delegation_results';
    const shown = coded ? t(`turnInspector.eventLabel.${type}.${label}`, { defaultValue: '' }) : label;
    title = shown ? t('turnInspector.eventWithLabel', { event, label: shown }) : event;
  }
  return (
    <li className="rounded-lg border border-border-subtle p-2" data-step-kind={step.kind}>
      <div className="flex items-baseline justify-between gap-2">
        <p className="m-0 min-w-0 break-words text-sm font-medium">{title}</p>
        <p className="m-0 shrink-0 text-xs text-text-secondary" dir="ltr">
          {step.offsetMs !== null && <span>+{duration(step.offsetMs)}</span>}
          {step.durationMs !== null && step.kind !== 'event' && <span> · {duration(step.durationMs)}</span>}
        </p>
      </div>
      {step.kind === 'tool' && step.preview && <p className="m-0 break-all font-mono text-xs text-text-secondary" dir="ltr">{step.preview}</p>}
      {step.kind !== 'event' && <ShareBar durationMs={step.durationMs} turnMs={turnMs} />}
      {step.kind === 'request' && <RequestBody step={step} format={format} />}
      {step.kind === 'tool' && <ToolBody step={step} format={format} />}
      <OriginalRecords key={step.seqs.join(',')} seqs={step.seqs} turnSeq={turnSeq} scope={scope} />
    </li>
  );
}
