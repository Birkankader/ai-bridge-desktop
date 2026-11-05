import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeMemoryEntry, type NativeMemoryView } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSection } from '../common';

const MAX_KEY = 64;
const MAX_TEXT = 500;

const field = 'w-full rounded-md border border-border-default bg-transparent px-2 py-1 text-sm text-text-primary focus:border-border-focus focus:outline-none';
const small = 'm-0 text-xs text-text-secondary';

function changedOn(entry: NativeMemoryEntry, language: string | undefined): string {
  const when = entry.updatedAt ?? entry.createdAt;
  if (!when) return '';
  const date = new Date(when);
  if (Number.isNaN(date.getTime())) return '';
  try {
    return new Intl.DateTimeFormat(language, { dateStyle: 'medium' }).format(date);
  } catch {
    return date.toLocaleDateString();
  }
}

interface RowProps {
  entry: NativeMemoryEntry;
  busy: boolean;
  onUpdate: (key: string, text: string) => void;
  onDelete: (key: string) => void;
}

function EntryRow({ entry, busy, onUpdate, onDelete }: RowProps) {
  const { t, i18n } = useTranslation('settings');
  const [text, setText] = useState(entry.text);
  const date = changedOn(entry, i18n?.language);
  return (
    <li data-memory-entry={entry.key} className="space-y-1 py-3">
      <div className="flex flex-wrap items-center gap-2">
        <span dir="ltr" className="min-w-0 break-all font-mono text-[0.8846rem] text-text-primary">{entry.key}</span>
        {entry.source === 'chat' && <span className="text-xs text-text-secondary">{t('memory.fromChat')}</span>}
        {date && <span className="text-xs text-text-tertiary">{t('memory.changed', { date })}</span>}
        <button
          type="button"
          data-memory-delete
          disabled={busy}
          aria-label={`${t('memory.delete')}: ${entry.key}`}
          onClick={() => onDelete(entry.key)}
          className="ms-auto rounded-md px-2 py-1 text-sm text-state-error-fg hover:bg-surface-hover disabled:opacity-50"
        >
          {t('memory.delete')}
        </button>
      </div>
      <textarea
        value={text}
        title={entry.text}
        aria-label={`${t('memory.text')}: ${entry.key}`}
        maxLength={MAX_TEXT}
        rows={2}
        disabled={busy}
        onChange={(event) => setText(event.target.value)}
        onBlur={() => { if (text.trim() !== entry.text) onUpdate(entry.key, text); }}
        className={`${field} resize-none`}
      />
    </li>
  );
}

/**
 * Memory of the built-in agent: short facts and preferences kept for every chat, off until turned on.
 * Global only. What the user types here is the user's own act; the agent's saves go through an approval
 * card in the chat. The entries are added to a built-in chat's prompt when it starts.
 */
export function MemoryPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [view, setView] = useState<NativeMemoryView | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const [key, setKey] = useState('');
  const [text, setText] = useState('');
  // Counted up when a refused change reloads the list, so every row starts again from what is saved.
  const [revision, setRevision] = useState(0);
  // The switch has its own flag: a click on it must not be lost to a row's save that is in flight.
  const [switching, setSwitching] = useState(false);
  const listRef = useRef<HTMLUListElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  const keyRef = useRef<HTMLInputElement>(null);
  // Where focus goes once the control it was on is gone: the delete button now at this index, or the add button.
  const refocus = useRef<{ index: number } | 'add' | null>(null);

  const load = useCallback(async () => {
    try {
      setView(await send<NativeMemoryView>(MessageType.GET_NATIVE_MEMORY, {}));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  // Put focus where the keyboard user was: the control they used may be gone (a deleted row, the folded form).
  useEffect(() => {
    const target = refocus.current;
    if (target === null) return;
    refocus.current = null;
    if (target === 'add') {
      addRef.current?.focus();
      return;
    }
    const buttons = listRef.current?.querySelectorAll<HTMLElement>('[data-memory-delete]');
    if (buttons && buttons.length > 0) buttons[Math.min(target.index, buttons.length - 1)].focus();
    else addRef.current?.focus();
  }, [view, adding]);

  useEffect(() => {
    if (adding) keyRef.current?.focus();
  }, [adding]);

  const run = async (type: MessageType, payload: Record<string, unknown>): Promise<boolean> => {
    setBusy(true);
    setError('');
    try {
      setView(await send<NativeMemoryView>(type, payload));
      return true;
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      // What a row shows goes back to what is saved.
      setRevision((value) => value + 1);
      await load();
      return false;
    } finally {
      setBusy(false);
    }
  };

  const add = async () => {
    if (!key.trim() || !text.trim()) return;
    if (await run(MessageType.CREATE_NATIVE_MEMORY_ENTRY, { key: key.trim(), text })) {
      refocus.current = 'add';
      setAdding(false);
      setKey('');
      setText('');
    }
  };

  const entries = view?.entries ?? [];
  return (
    <SettingSection
      title={t('memory.title')}
      description={t('memory.description')}
      titleAction={view && (
        <span className="flex items-center gap-2">
          <span className="text-xs text-text-secondary">{t('memory.enabled')}</span>
          <ToggleSwitch
            checked={view.enabled}
            disabled={switching}
            ariaLabel={t('memory.enabled')}
            onChange={(enabled) => {
              setSwitching(true);
              void run(MessageType.UPDATE_NATIVE_MEMORY, { enabled }).finally(() => setSwitching(false));
            }}
          />
        </span>
      )}
    >
      {view?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{view.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {isConnected && view && (
        <>
          {!view.enabled && <p className={`${small} pb-1`}>{t('memory.offNote')}</p>}
          <p className={`${small} pb-1`}>
            {t('memory.usage', { entries: entries.length, maxEntries: view.maxEntries, bytes: view.bytes, maxBytes: view.maxBytes })}
          </p>
          {entries.length === 0
            ? <p className="py-2 text-sm text-text-secondary">{t('memory.empty')}</p>
            : <ul ref={listRef} className="m-0 list-none divide-y divide-border-default p-0">
              {entries.map(entry => (
                <EntryRow
                  key={`${entry.key}:${entry.updatedAt ?? ''}:${revision}`}
                  entry={entry}
                  busy={busy}
                  onUpdate={(entryKey, value) => { void run(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, { key: entryKey, text: value }); }}
                  onDelete={(entryKey) => {
                    refocus.current = { index: entries.findIndex(item => item.key === entryKey) };
                    void run(MessageType.DELETE_NATIVE_MEMORY_ENTRY, { key: entryKey });
                  }}
                />
              ))}
            </ul>}
          {/* Add and Cancel are buttons here, against the no-save-button rule: a new entry needs both a name and a
              text, and saving on blur would fire on Cancel and on moving from the name to the text. */}
          {adding
            ? <form
              className="mt-2 space-y-2"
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
                  maxLength={MAX_TEXT}
                  disabled={busy}
                  onChange={(event) => setText(event.target.value)}
                  className={`${field} mt-1`}
                />
              </label>
              <div className="flex gap-2">
                <button
                  type="submit"
                  disabled={busy || !key.trim() || !text.trim()}
                  className="rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-hover disabled:opacity-50"
                >
                  {t('memory.save')}
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => { refocus.current = 'add'; setAdding(false); setKey(''); setText(''); }}
                  className="rounded-md px-3 py-1 text-sm text-text-secondary hover:bg-surface-hover disabled:opacity-50"
                >
                  {t('memory.cancel')}
                </button>
              </div>
            </form>
            : <button
              ref={addRef}
              type="button"
              disabled={busy}
              onClick={() => setAdding(true)}
              className="mt-2 rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-hover disabled:opacity-50"
            >
              {t('memory.add')}
            </button>}
        </>
      )}
    </SettingSection>
  );
}
