import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { MAX_KEY, button, field, quietButton } from './shared';

interface Props {
  busy: boolean;
  /** Resolves to whether the entry was saved; the form then closes itself through `onClose`. */
  onAdd: (key: string, text: string) => Promise<boolean>;
  onClose: () => void;
}

/**
 * The form that adds one entry. Add and Cancel are buttons here, against the no-save-button rule: a new
 * entry needs both a name and a text, and saving on blur would fire on Cancel and on moving from the
 * name to the text.
 */
export function AddEntryForm({ busy, onAdd, onClose }: Props) {
  const { t } = useTranslation('settings');
  const [key, setKey] = useState('');
  const [text, setText] = useState('');
  const keyRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    keyRef.current?.focus();
  }, []);

  const add = async () => {
    if (!key.trim() || !text.trim()) return;
    if (await onAdd(key.trim(), text)) onClose();
  };

  return (
    <form
      className="mt-3 space-y-3 rounded-xl border border-border-default bg-surface-overlay p-3"
      onSubmit={(event) => { event.preventDefault(); void add(); }}
    >
      <label className="block text-xs font-medium text-text-secondary">
        {t('memory.key')}
        <input
          ref={keyRef}
          value={key}
          maxLength={MAX_KEY}
          dir="ltr"
          disabled={busy}
          onChange={(event) => setKey(event.target.value)}
          className={`${field} mt-1 font-mono`}
        />
      </label>
      <label className="block text-xs font-medium text-text-secondary">
        {t('memory.text')}
        <input
          value={text}
          disabled={busy}
          onChange={(event) => setText(event.target.value)}
          className={`${field} mt-1`}
        />
      </label>
      <div className="flex justify-end gap-2">
        <button type="button" disabled={busy} onClick={onClose} className={quietButton}>
          {t('memory.cancel')}
        </button>
        <button type="submit" disabled={busy || !key.trim() || !text.trim()} className={button}>
          {t('memory.save')}
        </button>
      </div>
    </form>
  );
}
