import { useId, useState } from 'react';
import { PaperAirplaneIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { useTranslation } from '@/i18n';
import type { MailEntry } from './mailTypes';

/** A place the model left for the user, such as "[which day suits you]". */
const GAP = /\[[^\][\n]{2,}\]/;

/**
 * The reply drafted for a mail that waits for the user: they read it, change it and send it, or leave
 * it. It goes out only with Send, which first asks who gets it (`onSend`).
 */
export function ReplyDraft({ mail, readOnly, sending, onChange, onSend }: {
  mail: MailEntry & { draft: string };
  /** On a paired device: a reply leaves only from the computer. */
  readOnly: boolean;
  sending: boolean;
  onChange: (draft: string) => void;
  onSend: (text: string, hasGap: boolean) => void;
}) {
  const { t } = useTranslation('mail');
  const id = useId();
  const [text, setText] = useState(mail.draft);
  // Another window changed the draft: it is taken over unless the user is in the middle of a change.
  const [known, setKnown] = useState(mail.draft);
  if (mail.draft !== known) {
    setKnown(mail.draft);
    if (text === known) setText(mail.draft);
  }
  const hasGap = GAP.test(text);
  const to = mail.replyTo || mail.from || t('nobody');
  if (readOnly) {
    return mail.draft === '' ? null : (
      <div className="max-w-[72ch] rounded-[8px] bg-surface-sunken px-3 py-2">
        <p className="m-0 text-xs font-medium text-text-tertiary">{t('reply.label', { name: to })}</p>
        <p dir="auto" className="m-0 mt-1 whitespace-pre-wrap text-sm leading-relaxed text-text-primary">{mail.draft}</p>
        <p className="m-0 mt-1 text-xs text-text-tertiary">{t('reply.onComputer')}</p>
      </div>
    );
  }
  return (
    <div className="flex max-w-[72ch] flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium text-text-tertiary">{t('reply.label', { name: to })}</label>
      <GrowingTextarea
        id={id}
        dir="auto"
        value={text}
        disabled={sending}
        placeholder={t('reply.placeholder')}
        aria-describedby={hasGap ? `${id}-gap` : undefined}
        onChange={event => setText(event.target.value)}
        onBlur={() => { if (text !== mail.draft) onChange(text); }}
        className="w-full rounded-[8px] border border-border-subtle bg-surface-sunken px-3 py-2 text-sm leading-relaxed text-text-primary placeholder:text-text-tertiary focus:border-accent-primary focus:outline-none disabled:opacity-60"
      />
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <Button variant="primary" size="sm" disabled={sending || text.trim() === ''} onClick={() => onSend(text, hasGap)}>
          <PaperAirplaneIcon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />{t(sending ? 'reply.sending' : 'reply.send')}
        </Button>
        {hasGap && <p id={`${id}-gap`} className="m-0 text-xs text-state-warning-fg">{t('reply.gap')}</p>}
      </div>
    </div>
  );
}
