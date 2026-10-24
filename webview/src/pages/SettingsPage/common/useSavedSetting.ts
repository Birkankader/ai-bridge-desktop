import { useCallback, useEffect, useRef, useState } from 'react';
import toast from 'react-hot-toast';
import { useTranslation } from '@/i18n';

export type SettingSaveState = 'idle' | 'pending' | 'saving' | 'saved' | 'error';

/** A local draft stays responsive while persistence is slow or fails. */
export function useSavedSetting<T>(
  storedValue: T,
  persist: (value: T) => Promise<void>,
  label: string,
  delayMs = 0,
) {
  const { t } = useTranslation('settings');
  const [value, setValue] = useState(storedValue);
  const [state, setState] = useState<SettingSaveState>('idle');
  const draft = useRef({ value: storedValue, revision: 0, dirty: false, submitted: -1 });
  const timer = useRef<ReturnType<typeof setTimeout>>();
  const mounted = useRef(true);
  const persistRef = useRef(persist);
  persistRef.current = persist;

  const flush = useCallback(() => {
    clearTimeout(timer.current);
    timer.current = undefined;
    const current = draft.current;
    if (!current.dirty || current.submitted === current.revision) return;
    const { value: next, revision } = current;
    current.submitted = revision;
    // Capture the original scope/project's writer before starting asynchronous work.
    const write = persistRef.current;
    if (mounted.current) setState('saving');
    void (async () => {
      try {
        await write(next);
        if (draft.current.revision !== revision) return;
        draft.current.dirty = false;
        if (mounted.current) setState('saved');
      } catch {
        if (draft.current.revision !== revision) return;
        draft.current.submitted = -1;
        // Keep the failed value available for Retry, instead of replacing the draft.
        if (mounted.current) setState('error');
        else toast.error(t('save.failedFor', { label }));
      }
    })();
  }, [label, t]);

  const change = useCallback((next: T) => {
    draft.current = { value: next, revision: draft.current.revision + 1, dirty: true, submitted: -1 };
    setValue(next);
    setState('pending');
    clearTimeout(timer.current);
    if (delayMs > 0) timer.current = setTimeout(flush, delayMs);
    else flush();
  }, [delayMs, flush]);

  useEffect(() => {
    // Backend pushes/refetches must not overwrite a pending or failed local draft.
    if (!draft.current.dirty) {
      draft.current.value = storedValue;
      setValue(storedValue);
    }
  }, [storedValue]);

  const flushRef = useRef(flush);
  flushRef.current = flush;
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      // Closing settings or switching scope must not discard the debounce window.
      // GeneralSettings keys the editor by scope/project, so this flush keeps its writer.
      if (timer.current !== undefined) flushRef.current();
    };
  }, []);

  return { value, state, change, flush };
}
