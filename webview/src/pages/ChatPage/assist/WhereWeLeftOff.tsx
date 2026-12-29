import { useEffect, useMemo, useState } from 'react';
import { ArrowPathIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, parseFieldError } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { InputBanner } from '../InputBanner';
import { chatText, lastSaidAt } from './chatText';
import { ASSIST_TIMEOUT_MS, useAssistReady } from './useAssistReady';

/** A chat left alone this long is one the user comes back to. */
const AWAY_MS = 8 * 60 * 60 * 1000;
/** A chat this short is read faster than its summary. */
const MIN_MESSAGES = 6;

/** The answer of `SUMMARIZE_CHAT`. */
export interface ChatSummary {
  about: string;
  done: string[];
  open: string[];
}

/** What this window asked for or closed, per chat and the time of its last message. */
const kept = new Map<string, ChatSummary | 'closed'>();

/** Asked from the command palette, for the chat on screen whatever its age. */
const SUMMARIZE_EVENT = 'aibridge:summarize-chat';
export function askWhereWeLeftOff(): void {
  window.dispatchEvent(new Event(SUMMARIZE_EVENT));
}

/** For tests: a window that has just opened. */
export function forgetSummaries(): void {
  kept.clear();
}

/**
 * Above the composer when the user comes back to a built-in chat after a while: the offer to sum up
 * where it stands, and then the summary, until it is closed or the chat goes on. Nothing goes to the
 * model before the click. Mounted per chat (its `key`).
 */
export function WhereWeLeftOff({ sessionId, messages, active }: {
  sessionId: string;
  messages: readonly LoadedMessageDto[];
  active: boolean;
}) {
  const { t, i18n } = useTranslation('chat');
  const { send } = useBridgeContext();
  const saidAt = useMemo(() => lastSaidAt(messages), [messages]);
  const key = `${sessionId}@${saidAt}`;
  const [, redraw] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const state = kept.get(key);
  const keep = (value: ChatSummary | 'closed') => {
    kept.set(key, value);
    redraw((n) => n + 1);
  };
  const away = !active && saidAt !== null && messages.length >= MIN_MESSAGES && Date.now() - saidAt > AWAY_MS;
  const ready = useAssistReady(true);

  const summarize = async () => {
    if (busy) return;
    const text = chatText(messages);
    if (!text) return;
    setBusy(true);
    setError('');
    try {
      const language = i18n.language.startsWith('tr') ? 'tr' : 'en';
      keep(await send<ChatSummary>(MessageType.SUMMARIZE_CHAT, { text, language }, { timeout: ASSIST_TIMEOUT_MS }));
    } catch (caught) {
      setError(parseFieldError(caught instanceof Error ? caught.message : String(caught)).message);
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    const asked = () => void summarize();
    window.addEventListener(SUMMARIZE_EVENT, asked);
    return () => window.removeEventListener(SUMMARIZE_EVENT, asked);
  });

  if (state && state !== 'closed') return <Summary summary={state} onClose={() => keep('closed')} />;
  if (busy) {
    return (
      <div role="status" data-left-off="busy">
        <InputBanner message={<span className="flex items-center gap-2"><ArrowPathIcon className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />{t('leftOff.busy')}</span>} />
      </div>
    );
  }
  if (error) {
    return (
      <div role="alert" data-left-off="failed">
        <InputBanner message={t('leftOff.failed', { reason: error })} onClose={() => { setError(''); keep('closed'); }}
          actions={<Button size="sm" onClick={() => void summarize()}>{t('leftOff.again')}</Button>} />
      </div>
    );
  }
  if (state === 'closed' || !away || !ready) return null;
  return (
    <div data-left-off="offer">
      <InputBanner message={t('leftOff.offer')} onClose={() => keep('closed')}
        actions={<Button size="sm" onClick={() => void summarize()}>{t('leftOff.action')}</Button>} />
    </div>
  );
}

function Summary({ summary, onClose }: { summary: ChatSummary; onClose: () => void }) {
  const { t } = useTranslation('chat');
  return (
    <section data-left-off="summary" aria-label={t('leftOff.title')}
      className="mb-2 max-h-[40vh] overflow-y-auto rounded-[10px] border border-border-subtle bg-surface-raised px-3.5 py-3 text-sm">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <h2 className="m-0 text-label font-medium text-text-tertiary">{t('leftOff.title')}</h2>
          <p className="m-0 mt-1 text-text-primary">{summary.about}</p>
        </div>
        <button type="button" onClick={onClose} aria-label={t('leftOff.close')}
          className="shrink-0 rounded p-0.5 text-text-tertiary hover:bg-surface-hover hover:text-text-primary">
          <XMarkIcon className="h-4 w-4" />
        </button>
      </div>
      <Lines title={t('leftOff.done')} lines={summary.done} mark="bg-state-success-fg" />
      <Lines title={t('leftOff.open')} lines={summary.open} mark="bg-state-warning-fg" />
    </section>
  );
}

function Lines({ title, lines, mark }: { title: string; lines: string[]; mark: string }) {
  if (lines.length === 0) return null;
  return (
    <>
      <h3 className="m-0 mt-2.5 text-label font-medium text-text-tertiary">{title}</h3>
      <ul className="m-0 mt-1 list-none space-y-1 p-0">
        {lines.map((line) => (
          <li key={line} className="flex gap-2 text-text-secondary">
            <span aria-hidden="true" className={`mt-[7px] h-1.5 w-1.5 shrink-0 rounded-full ${mark}`} />
            <span className="min-w-0 break-words">{line}</span>
          </li>
        ))}
      </ul>
    </>
  );
}
