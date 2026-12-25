import { useCallback, useEffect, useRef, useState } from 'react';
import { PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeMemoryEntry, type NativeMemoryView } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { Button } from '@/components/Button';
import { SettingSection } from '../common';
import { AddEntryForm } from './Memory/AddEntryForm';
import { MemoryOptions } from './Memory/MemoryOptions';
import { MemoryPending } from './Memory/MemoryPending';
import { MemoryProjects } from './Memory/MemoryProjects';
import { heading, iconButton, inlineText, keyChip, shortDate, type RunMemory } from './Memory/shared';

interface RowProps {
  entry: NativeMemoryEntry;
  busy: boolean;
  onUpdate: (key: string, text: string) => void;
  onDelete: (key: string) => void;
}

function EntryRow({ entry, busy, onUpdate, onDelete }: RowProps) {
  const { t, i18n } = useTranslation('settings');
  const [text, setText] = useState(entry.text);
  const date = shortDate(entry.updatedAt ?? entry.createdAt, i18n?.language);
  return (
    <li data-memory-entry={entry.key} className="group py-3">
      <div className="flex items-center gap-2">
        <span dir="ltr" className={keyChip}>{entry.key}</span>
        {entry.source === 'chat' && <span className="shrink-0 text-xs text-text-secondary">{t('memory.fromChat')}</span>}
        {date && <span className="shrink-0 text-xs text-text-tertiary">{t('memory.changed', { date })}</span>}
        <button
          type="button"
          data-memory-delete
          disabled={busy}
          aria-label={`${t('memory.delete')}: ${entry.key}`}
          title={t('memory.delete')}
          onClick={() => onDelete(entry.key)}
          className={`ms-auto ${iconButton}`}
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
        className={inlineText}
      />
    </li>
  );
}

/**
 * Memory of the built-in agent, on unless turned off and without a limit on what is stored: the
 * entries for every chat, and each project's rules and notes. What the user types here is the user's
 * own act. The agent's saves for every chat go through an approval card; a save that needed one while
 * nobody was there waits here. A chat carries memory at its start up to the ceiling set here.
 *
 * What waits for an answer comes first, then what is remembered; the switches, set once, come last.
 */
export function MemoryPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [view, setView] = useState<NativeMemoryView | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  // Counted up when a refused change reloads the list, so every row starts again from what is saved.
  const [revision, setRevision] = useState(0);
  // The switch has its own flag: a click on it must not be lost to a row's save that is in flight.
  const [switching, setSwitching] = useState(false);
  const panelRef = useRef<HTMLDivElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  // Where focus goes once the control it was on is gone: the one of these now at this index, or the add button.
  const refocus = useRef<{ among: string; index: number } | 'add' | null>(null);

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
    const left = panelRef.current?.querySelectorAll<HTMLElement>(target.among);
    if (left && left.length > 0) left[Math.min(target.index, left.length - 1)].focus();
    else addRef.current?.focus();
  }, [view, adding]);

  // Leaving a text saves it, and every control is disabled meanwhile, the one the keyboard was moving to
  // as well: it gets the keyboard once it is enabled again.
  const movingTo = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (busy) return;
    if (document.activeElement === document.body) movingTo.current?.focus({ preventScroll: true });
    movingTo.current = null;
  }, [busy]);

  const run: RunMemory = async (type, payload) => {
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
          <div ref={panelRef} className="space-y-6"
            onBlur={(event) => { movingTo.current = event.relatedTarget as HTMLElement | null; }}>
            {!view.enabled && (
              <p className="m-0 rounded-lg bg-surface-hover px-3 py-2 text-sm text-text-secondary">{t('memory.offNote')}</p>
            )}
            <MemoryPending
              pending={view.pending ?? []}
              busy={busy}
              run={run}
              onAnswer={(index) => { refocus.current = { among: '[data-memory-pending-item]', index }; }}
            />
            <section data-memory-every-chat aria-label={t('memory.everyChat')}>
              {/* The add button sits above the list: memory has no size limit, so the list can be long. */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className={heading}>{t('memory.everyChat')}</h3>
                  {/* Nothing to count while it is empty. */}
                  {entries.length > 0 && (
                    <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('memory.usage', { entries: entries.length, bytes: view.bytes })}</p>
                  )}
                </div>
                {!adding && (
                  <Button variant="line" ref={addRef} disabled={busy} onClick={() => setAdding(true)}>
                    <PlusIcon aria-hidden className="h-4 w-4" />
                    {t('memory.add')}
                  </Button>
                )}
              </div>
              {adding && (
                <AddEntryForm
                  busy={busy}
                  onAdd={(key, text) => run(MessageType.CREATE_NATIVE_MEMORY_ENTRY, { key, text })}
                  onClose={() => { refocus.current = 'add'; setAdding(false); }}
                />
              )}
              {entries.length === 0
                ? <p className="m-0 mt-3 rounded-lg border border-dashed border-border-default px-3 py-5 text-center text-sm text-text-secondary">{t('memory.empty')}</p>
                : <ul className="m-0 mt-2 list-none divide-y divide-border-subtle p-0">
                  {entries.map(entry => (
                    <EntryRow
                      key={`${entry.key}:${entry.updatedAt ?? ''}:${revision}`}
                      entry={entry}
                      busy={busy}
                      onUpdate={(entryKey, value) => { void run(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, { key: entryKey, text: value }); }}
                      onDelete={(entryKey) => {
                        refocus.current = { among: '[data-memory-delete]', index: entries.findIndex(item => item.key === entryKey) };
                        void run(MessageType.DELETE_NATIVE_MEMORY_ENTRY, { key: entryKey });
                      }}
                    />
                  ))}
                </ul>}
            </section>
            <MemoryProjects projects={view.projects ?? []} busy={busy} revision={revision} run={run} />
            <MemoryOptions view={view} run={run} />
          </div>
        )}
      </div>
    </SettingSection>
  );
}
