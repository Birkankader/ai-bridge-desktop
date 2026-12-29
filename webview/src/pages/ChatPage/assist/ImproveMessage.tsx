import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowPathIcon, SparklesIcon } from '@heroicons/react/24/outline';
import { Tooltip } from '@/components/Tooltip';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, parseFieldError } from '@/shared';
import { ASSIST_TIMEOUT_MS } from './useAssistReady';

/** Shorter than this there is nothing to write more clearly; longer than the core takes, neither. */
const MIN_CHARS = 15;
const MAX_CHARS = 5000;

/**
 * The composer's message, written more clearly by the user's own model on a click. It replaces the
 * message in the box and never sends it; Undo puts the user's words back, until they type on. An
 * answer that comes after the user changed the message is dropped: what they wrote is newer.
 */
export function useImproveMessage({ ready, value, onChange }: {
  ready: boolean;
  value: string;
  onChange: (text: string) => void;
}) {
  const { send } = useBridgeContext();
  const { t } = useTranslation('chat');
  const [asked, setAsked] = useState<string | null>(null);
  const [change, setChange] = useState<{ before: string; after: string } | null>(null);
  const [error, setError] = useState('');
  const now = useRef(value);
  now.current = value;
  const request = useRef(0);
  useEffect(() => () => { request.current += 1; }, []);

  const busy = asked !== null && asked === value;
  const improved = change !== null && change.after === value;
  const text = value.trim();
  const available = ready && !improved && text.length >= MIN_CHARS && text.length <= MAX_CHARS && !text.startsWith('/');

  useEffect(() => setError(''), [value]);

  const improve = useCallback(async () => {
    const before = now.current;
    const mine = ++request.current;
    setAsked(before);
    setError('');
    try {
      const answer = await send<{ text?: string }>(MessageType.IMPROVE_MESSAGE, { text: before }, { timeout: ASSIST_TIMEOUT_MS });
      if (mine !== request.current || now.current !== before || !answer.text) return;
      setChange({ before, after: answer.text });
      onChange(answer.text);
    } catch (caught) {
      if (mine === request.current && now.current === before) {
        setError(t('improve.failed', { reason: parseFieldError(caught instanceof Error ? caught.message : String(caught)).message }));
      }
    } finally {
      if (mine === request.current) setAsked(null);
    }
  }, [send, onChange, t]);

  const undo = useCallback(() => {
    if (!change) return;
    onChange(change.before);
    setChange(null);
  }, [change, onChange]);

  return { available, busy, improved, error, improve, undo };
}

export type ImproveMessage = ReturnType<typeof useImproveMessage>;

/** The button of the composer's bar, there while the message can be written more clearly. */
export function ImproveMessageButton({ state, onDone }: { state: ImproveMessage; onDone: () => void }) {
  const { t } = useTranslation('chat');
  if (!state.available && !state.busy) return null;
  return (
    <Tooltip content={state.busy ? t('improve.busy') : t('improve.hint')} placement="top">
      <button type="button" className="workbench-composer-control" aria-label={t('improve.action')} aria-busy={state.busy}
        disabled={state.busy} data-improve-message onMouseDown={(event) => event.preventDefault()}
        onClick={() => { void state.improve().then(onDone); }}>
        {state.busy ? <ArrowPathIcon className="h-4 w-4 animate-spin" aria-hidden="true" /> : <SparklesIcon className="h-4 w-4" aria-hidden="true" />}
      </button>
    </Tooltip>
  );
}

/** Under the message: that it was rewritten, with the way back, or why it was not. */
export function ImproveMessageNote({ state, onDone }: { state: ImproveMessage; onDone: () => void }) {
  const { t } = useTranslation('chat');
  if (state.error) return <p role="alert" className="m-0 px-3 pb-1.5 text-xs text-state-error-fg">{state.error}</p>;
  if (!state.improved) return null;
  return (
    <p role="status" data-improved-message className="m-0 flex items-center gap-1.5 px-3 pb-1.5 text-xs text-text-tertiary">
      <SparklesIcon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      <span>{t('improve.done')}</span>
      <button type="button" className="rounded font-medium text-text-link hover:underline focus-visible:outline focus-visible:outline-1"
        onMouseDown={(event) => event.preventDefault()} onClick={() => { state.undo(); onDone(); }}>
        {t('improve.undo')}
      </button>
    </p>
  );
}
