import { useEffect, useRef, useState, type InputHTMLAttributes } from 'react';
import { SettingSaveStatus } from '../common/SettingSaveStatus';
import type { SettingSaveState } from '../common/useSavedSetting';

/**
 * A text field of the bug report settings that saves when it loses the focus or on Enter, and only
 * a value that changed: an address half typed is not a value the core would take. A save the core
 * refuses says why under the field, and keeps what was typed for another try.
 */
export function BugReportField({ stored, onSave, label, className, ...input }: {
  stored: string;
  onSave: (value: string) => Promise<void>;
  label: string;
  className: string;
} & Omit<InputHTMLAttributes<HTMLInputElement>, 'value' | 'onChange' | 'onBlur' | 'className'>) {
  const [draft, setDraft] = useState(stored);
  const [state, setState] = useState<SettingSaveState>('idle');
  const [detail, setDetail] = useState<string | undefined>();
  const editing = useRef(false);

  // A value that changed elsewhere (another window, the file) shows unless the user is typing.
  useEffect(() => {
    if (!editing.current) setDraft(stored);
  }, [stored]);

  const commit = async () => {
    const next = draft.trim();
    editing.current = false;
    if (next === stored.trim()) {
      setDraft(stored);
      return;
    }
    setState('saving');
    setDetail(undefined);
    try {
      await onSave(next);
      setState('saved');
    } catch (error) {
      editing.current = true;
      setState('error');
      setDetail(error instanceof Error && error.message ? error.message : undefined);
    }
  };

  return (
    <div aria-busy={state === 'saving'}>
      <input
        type="text"
        {...input}
        value={draft}
        onChange={(event) => { editing.current = true; setDraft(event.target.value); }}
        onBlur={() => void commit()}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
            event.preventDefault();
            void commit();
          }
        }}
        aria-label={label}
        aria-invalid={state === 'error' || undefined}
        className={`rounded-lg border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary ${className}`}
      />
      <SettingSaveStatus state={state} label={label} detail={detail} onRetry={() => void commit()} />
    </div>
  );
}
