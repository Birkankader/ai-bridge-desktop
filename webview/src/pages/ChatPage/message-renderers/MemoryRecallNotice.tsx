import { useId, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType, type EngineEvent, type NativeMemoryRecalledEntry } from '@/shared';

type Recall = Extract<EngineEvent, { type: 'memory_recall' }>;
/** `marked` with an error: whether the entry is still marked after the request the core refused. */
type State = 'busy' | 'marked' | { error: string; marked: boolean };

const rowId = (entry: NativeMemoryRecalledEntry) => `${entry.folder}:${entry.key}`;

/**
 * The entries marked not helpful from a recall line in this window, by folder, key and hash, so a
 * line drawn again (the chat reopened, a page of history loaded) still shows the mark and its Undo.
 * The entry's file is the record; this only remembers what this window did.
 */
const markedHere = new Set<string>();
const markId = (entry: NativeMemoryRecalledEntry) => `${entry.folder}:${entry.key}:${entry.hash}`;

/** For tests: forget the marks made in this window. */
export function forgetRecallMarks(): void {
  markedHere.clear();
}

/**
 * The entries of a project's memory the app reminded the model of: one quiet line with their names,
 * and under Details each entry with **Not helpful**. A note marked so is given again only when a
 * message names it, until the user takes the mark back (here with Undo, or in Settings) or the note
 * is saved again. The core refuses the mark with a reason when the entry changed since this chat
 * was shown it.
 */
export function MemoryRecallNotice({ event }: { event: Recall }) {
  const { t } = useTranslation('chat');
  const { send } = useBridge();
  const listId = useId();
  const [open, setOpen] = useState(false);
  const entries = Array.isArray(event.entries) ? event.entries : [];
  const [states, setStates] = useState<Record<string, State>>(() => Object.fromEntries(
    entries.filter(entry => markedHere.has(markId(entry))).map(entry => [rowId(entry), 'marked' as const])));
  const set = (id: string, state: State) => setStates(current => ({ ...current, [id]: state }));

  const mark = async (entry: NativeMemoryRecalledEntry, helpful: boolean) => {
    const id = rowId(entry);
    set(id, 'busy');
    try {
      await send(MessageType.UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL,
        { folder: entry.folder, key: entry.key, hash: entry.hash, helpful });
      if (helpful) markedHere.delete(markId(entry));
      else markedHere.add(markId(entry));
      setStates(current => {
        const next = { ...current };
        if (helpful) delete next[id];
        else next[id] = 'marked';
        return next;
      });
    } catch (caught) {
      set(id, { error: caught instanceof Error ? caught.message : String(caught), marked: helpful });
    }
  };

  return (
    <div data-memory-recall className="justify-center py-3" role="status" aria-live="polite">
      <div className="rounded-lg border border-border-default/50 bg-surface-hover px-4 py-2 text-2xs text-text-secondary">
        <div className="flex flex-wrap items-baseline gap-x-2">
          <span className="min-w-0 flex-1 whitespace-pre-wrap break-words font-mono">
            {t('native.memoryNotice.recalled', { count: entries.length, keys: entries.map(entry => entry.key).join(', ') })}
          </span>
          <button
            type="button"
            aria-expanded={open}
            aria-controls={listId}
            className="shrink-0 text-text-link hover:underline"
            onClick={() => setOpen(value => !value)}
          >
            {t('native.memoryNotice.details')}
          </button>
        </div>
        {open && (
          <div id={listId}>
            <ul className="m-0 mt-1.5 list-none space-y-1.5 p-0">
              {entries.map(entry => {
                const id = rowId(entry);
                const state = states[id];
                const marked = state === 'marked' || (typeof state === 'object' && state.marked);
                return (
                  <li key={id} data-memory-recall-entry={entry.key} className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                    <span dir="ltr" className="break-all rounded bg-surface-overlay px-1 py-0.5 font-mono text-text-primary">{entry.key}</span>
                    <span className="shrink-0 text-text-tertiary">{t(entry.type === 'rule' ? 'native.memory.rule' : 'native.memory.note')}</span>
                    <span className="min-w-0 flex-1 basis-48 break-words text-text-primary">{entry.summary}</span>
                    {marked
                      ? <>
                          <span className="shrink-0 text-text-tertiary">{t('native.memoryNotice.markedNotHelpful')}</span>
                          <button
                            type="button"
                            aria-label={`${t('native.memoryNotice.undo')}: ${entry.key}`}
                            className="shrink-0 text-text-link hover:underline"
                            onClick={() => void mark(entry, true)}
                          >
                            {t('native.memoryNotice.undo')}
                          </button>
                        </>
                      : <button
                          type="button"
                          disabled={state === 'busy'}
                          aria-label={`${t('native.memoryNotice.notHelpful')}: ${entry.key}`}
                          className="shrink-0 text-text-link hover:underline disabled:opacity-50"
                          onClick={() => void mark(entry, false)}
                        >
                          {t('native.memoryNotice.notHelpful')}
                        </button>}
                    {typeof state === 'object' && <span role="alert" className="w-full text-state-error-fg">{state.error}</span>}
                  </li>
                );
              })}
            </ul>
            <p className="m-0 mt-1.5 text-text-tertiary">{t('native.memoryNotice.notHelpfulHint')}</p>
          </div>
        )}
      </div>
    </div>
  );
}
