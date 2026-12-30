import { useId, useRef, useState, type FormEvent } from 'react';
import { ChevronRightIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useTranslation } from '@/i18n';

/**
 * The user's list of senders no reply is drafted for: a name, an address or `@` and a domain. One
 * line until it is opened. Their mail is still summed up and still waits for an answer.
 */
export function DraftRules({ rules, onAdd, onRemove }: {
  rules: readonly string[];
  /** False when the core did not take it; the page then says why. */
  onAdd: (rule: string) => Promise<boolean>;
  onRemove: (rule: string) => Promise<boolean>;
}) {
  const { t } = useTranslation('mail');
  const id = useId();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const add = async (event: FormEvent) => {
    event.preventDefault();
    const rule = text.trim();
    if (rule !== '' && await onAdd(rule)) setText('');
  };
  return (
    <section aria-label={t('rules.title')} className="space-y-2">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
        className="flex items-center gap-1.5 rounded-[6px] text-sm text-text-secondary hover:text-text-primary"
      >
        <ChevronRightIcon className={`h-3.5 w-3.5 shrink-0 transition-transform motion-reduce:transition-none ${open ? 'rotate-90' : 'rtl:rotate-180'}`} aria-hidden="true" />
        {t('rules.title')}
        {rules.length > 0 && <span className="tabular-nums text-text-tertiary">{rules.length}</span>}
      </button>
      {open && (
        <div id={id} className="space-y-3 rounded-[12px] border border-border-subtle bg-surface-raised p-4 shadow-token-sm">
          <p id={`${id}-hint`} className="m-0 max-w-[66ch] text-sm leading-relaxed text-text-secondary">{t('rules.hint')}</p>
          {rules.length > 0 && (
            <ul className="m-0 flex list-none flex-wrap gap-1.5 p-0">
              {rules.map(rule => (
                <li key={rule} className="flex max-w-full items-center rounded-full bg-surface-sunken ps-3 text-sm text-text-primary">
                  <bdi className="min-w-0 truncate" title={rule}>{rule}</bdi>
                  <button
                    type="button"
                    className={`${ICON_BUTTON_CLASS} shrink-0`}
                    aria-label={t('rules.remove', { sender: rule })}
                    title={t('rules.remove', { sender: rule })}
                    // The button goes with its row: the focus stays in the box.
                    onClick={() => { input.current?.focus(); void onRemove(rule); }}
                  >
                    <XMarkIcon className="h-3.5 w-3.5" aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <form onSubmit={event => void add(event)} className="flex flex-wrap items-center gap-2">
            <input
              ref={input}
              value={text}
              maxLength={200}
              dir="auto"
              aria-label={t('rules.input')}
              aria-describedby={`${id}-hint`}
              placeholder={t('rules.placeholder')}
              onChange={event => setText(event.target.value)}
              className="h-7 min-w-[200px] flex-1 rounded-[8px] border border-border-subtle bg-surface-sunken px-2.5 text-sm text-text-primary placeholder:text-text-tertiary focus:border-accent-primary focus:outline-none"
            />
            <Button type="submit" disabled={text.trim() === ''}>{t('rules.add')}</Button>
          </form>
        </div>
      )}
    </section>
  );
}
