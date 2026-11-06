import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { parseFieldError, type MessageType } from '@/shared';
import { field, fieldError, fieldHint, fieldLabel, quietButton } from './styles';

/** The core gives the model 180 seconds for a draft; the answer gets a little longer to arrive. */
export const DRAFT_TIMEOUT_MS = 190_000;

const messageOf = (caught: unknown) => parseFieldError(caught instanceof Error ? caught.message : String(caught)).message;

type Send = <R = unknown>(type: string, payload?: Record<string, unknown>, options?: { timeout?: number }) => Promise<R>;

interface Props<Draft> {
  /** `WRITE_NATIVE_AGENT_DRAFT` or `WRITE_NATIVE_SKILL_DRAFT`. */
  type: MessageType;
  send: Send;
  /** Fills the editor's fields; it may ask the user first. Nothing is saved. */
  onDrafted: (draft: Draft) => Promise<void> | void;
  disabled?: boolean;
}

/**
 * Draft with the model, on a new agent or a new skill: the user's sentence or two goes to one model
 * request, and what comes back fills the editor's fields for the user to read, change and save.
 * While it runs, Cancel stops waiting: the request still ends in the core, and its answer is
 * ignored. The core's refusal (no connection, words too long) is shown under the box.
 */
export function DraftBox<Draft>({ type, send, onDrafted, disabled = false }: Props<Draft>) {
  const { t } = useTranslation('teams');
  const ids = useId();
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  // Bumped by every request, Cancel and unmount, so only the latest answer of a mounted box counts.
  const asked = useRef(0);
  useEffect(() => () => { asked.current += 1; }, []);

  const draft = async () => {
    const words = text.trim();
    if (!words || busy) return;
    const mine = ++asked.current;
    setBusy(true);
    setError('');
    setNote('');
    try {
      const answer = await send<Draft>(type, { text: words }, { timeout: DRAFT_TIMEOUT_MS });
      if (mine !== asked.current) return;
      setBusy(false);
      await onDrafted(answer);
      if (mine === asked.current) setNote(t('draft.done'));
    } catch (caught) {
      if (mine !== asked.current) return;
      setBusy(false);
      setError(messageOf(caught));
    }
  };

  const cancel = () => {
    asked.current += 1;
    setBusy(false);
  };

  return (
    <section data-draft-box aria-labelledby={`${ids}-title`} className="space-y-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
      <h3 id={`${ids}-title`} className="m-0 text-sm font-medium text-text-primary">{t('draft.title')}</h3>
      <div>
        <label htmlFor={`${ids}-text`} className={fieldLabel}>{t('draft.label')}</label>
        <textarea
          id={`${ids}-text`}
          rows={2}
          value={text}
          disabled={busy || disabled}
          aria-describedby={[`${ids}-hint`, error && `${ids}-error`].filter(Boolean).join(' ')}
          onChange={(event) => { setText(event.target.value); setError(''); }}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
              event.preventDefault();
              void draft();
            }
          }}
          className={`${field} mt-1 resize-y`}
        />
        <p id={`${ids}-hint`} className={fieldHint}>{t('draft.hint')}</p>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {busy
          ? (
            <>
              <span role="status" data-draft-busy className="text-sm text-text-secondary">{t('draft.busy')}</span>
              <button type="button" onClick={cancel} className={quietButton}>{t('draft.cancel')}</button>
            </>
          )
          : <button type="button" disabled={disabled || !text.trim()} onClick={() => { void draft(); }} className={quietButton}>{t('draft.button')}</button>}
      </div>
      {error && <p id={`${ids}-error`} role="status" data-draft-error className={fieldError}>{error}</p>}
      {note && <p role="status" data-draft-note className="m-0 text-sm text-state-success-fg">{note}</p>}
    </section>
  );
}
