import { useCallback, useEffect, useRef, useState } from 'react';
import { PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeMemoryEntry, type NativeMemoryView } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSection } from '../common';

const MAX_KEY = 64;

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
const field = 'w-full rounded-lg border border-border-default bg-transparent px-2.5 py-1.5 text-sm text-text-primary focus:border-border-focus focus:outline-none';
const button = `inline-flex items-center gap-1.5 rounded-lg border border-border-default bg-surface-overlay px-3 py-1.5 text-sm text-text-primary transition-colors hover:bg-surface-hover disabled:opacity-50 ${FOCUS}`;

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
    <li data-memory-entry={entry.key} className="group py-3">
      <div className="flex items-center gap-2">
        <span dir="ltr" className="min-w-0 break-all rounded-md bg-surface-hover px-1.5 py-0.5 font-mono text-xs text-text-primary">{entry.key}</span>
        {entry.source === 'chat' && <span className="shrink-0 text-xs text-text-secondary">{t('memory.fromChat')}</span>}
        {date && <span className="shrink-0 text-xs text-text-tertiary">{t('memory.changed', { date })}</span>}
        <button
          type="button"
          data-memory-delete
          disabled={busy}
          aria-label={`${t('memory.delete')}: ${entry.key}`}
          title={t('memory.delete')}
          onClick={() => onDelete(entry.key)}
          className={`ms-auto shrink-0 rounded-md p-1.5 text-text-tertiary transition-colors hover:bg-surface-hover hover:text-state-error-fg disabled:opacity-50 ${FOCUS}`}
        >
          <TrashIcon aria-hidden className="h-4 w-4" />
        </button>
      </div>
      {/* Reads as text until it is pointed at or edited. A text is one line, so Enter leaves the
          field, which saves it. It grows with its text where the web view can size a field by it. */}
      <textarea
        value={text}
        title={entry.text}
        aria-label={`${t('memory.text')}: ${entry.key}`}
        rows={1}
        disabled={busy}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
            event.preventDefault();
            event.currentTarget.blur();
          }
        }}
        onBlur={() => { if (text.trim() !== entry.text) onUpdate(entry.key, text); }}
        className="-mx-2 mt-1 block max-h-40 w-[calc(100%+1rem)] resize-none overflow-y-auto rounded-lg border border-transparent bg-transparent px-2 py-1 text-sm leading-relaxed text-text-primary [field-sizing:content] hover:border-border-default focus:border-border-focus focus:outline-none"
      />
    </li>
  );
}

/**
 * Memory of the built-in agent: facts and preferences kept for every chat, on unless turned off and
 * without a size limit. Global only. What the user types here is the user's own act; the agent's saves
 * go through an approval card in the chat. The entries are added to a built-in chat's prompt when it
 * starts.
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
      <div className="pb-4">
        {view?.notice && <p role="status" className="m-0 pb-2 text-sm text-state-warning-fg">{view.notice}</p>}
        {error && <p role="alert" className="m-0 pb-2 text-sm text-state-error-fg">{error}</p>}
        {isConnected && view && (
          <>
            {!view.enabled && (
              <p className="m-0 mb-3 rounded-lg bg-surface-hover px-3 py-2 text-sm text-text-secondary">{t('memory.offNote')}</p>
            )}
            {/* The add button sits above the list: memory has no size limit, so the list can be long. */}
            <div className="flex flex-wrap items-center justify-between gap-2">
              {/* Nothing to count while it is empty; the empty line keeps the button at the end. */}
              <p className="m-0 text-xs text-text-tertiary">
                {entries.length > 0 && t('memory.usage', { entries: entries.length, bytes: view.bytes })}
              </p>
              {!adding && (
                <button ref={addRef} type="button" disabled={busy} onClick={() => setAdding(true)} className={button}>
                  <PlusIcon aria-hidden className="h-4 w-4" />
                  {t('memory.add')}
                </button>
              )}
            </div>
            {/* Add and Cancel are buttons here, against the no-save-button rule: a new entry needs both a name and a
                text, and saving on blur would fire on Cancel and on moving from the name to the text. */}
            {adding && (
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
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => { refocus.current = 'add'; setAdding(false); setKey(''); setText(''); }}
                    className={`rounded-lg px-3 py-1.5 text-sm text-text-secondary transition-colors hover:bg-surface-hover disabled:opacity-50 ${FOCUS}`}
                  >
                    {t('memory.cancel')}
                  </button>
                  <button type="submit" disabled={busy || !key.trim() || !text.trim()} className={button}>
                    {t('memory.save')}
                  </button>
                </div>
              </form>
            )}
            {entries.length === 0
              ? <p className="m-0 mt-3 rounded-lg border border-dashed border-border-default px-3 py-5 text-center text-sm text-text-secondary">{t('memory.empty')}</p>
              : <ul ref={listRef} className="m-0 mt-2 list-none divide-y divide-border-subtle p-0">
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
          </>
        )}
      </div>
    </SettingSection>
  );
}
