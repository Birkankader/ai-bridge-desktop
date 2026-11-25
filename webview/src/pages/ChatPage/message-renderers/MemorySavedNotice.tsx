import { useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType, type EngineEvent, type NativeMemorySavedEntry } from '@/shared';

type Saved = Extract<EngineEvent, { type: 'memory_saved' }>;
type State = 'busy' | 'undone' | { error: string };

const rowId = (entry: NativeMemorySavedEntry) => `${entry.folder}:${entry.key}`;

/** The line above the entries, by who saved them. */
const NOTICE: Record<string, string> = {
  chat: 'native.memoryNotice.chat',
  harness: 'native.memoryNotice.harness',
  curate: 'native.memoryNotice.curate',
};

/**
 * Entries that went into a project's memory without an approval card: saved by the agent, learned by
 * the app from a command that failed and was then fixed, or curated by the app after a turn that
 * showed a correction or a struggle. Each has an Undo, which takes that one
 * save back; the core refuses it with a reason when the entry changed since.
 */
export function MemorySavedNotice({ event }: { event: Saved }) {
  const { t } = useTranslation('chat');
  const { send } = useBridge();
  const [states, setStates] = useState<Record<string, State>>({});
  const set = (id: string, state: State) => setStates(current => ({ ...current, [id]: state }));

  const undo = async (entry: NativeMemorySavedEntry) => {
    const id = rowId(entry);
    set(id, 'busy');
    try {
      await send(MessageType.UNDO_NATIVE_MEMORY_ENTRY, { folder: entry.folder, key: entry.key, updatedAt: entry.updatedAt });
      set(id, 'undone');
    } catch (caught) {
      set(id, { error: caught instanceof Error ? caught.message : String(caught) });
    }
  };

  return (
    <div data-memory-saved role="status" className="my-2 rounded-lg border border-border-default/50 bg-surface-hover px-3 py-2 text-xs text-text-secondary">
      <p className="m-0">{t(NOTICE[event.source] ?? 'native.memoryNotice.chat')}</p>
      <ul className="m-0 mt-1.5 list-none space-y-1.5 p-0">
        {event.entries.map(entry => {
          const id = rowId(entry);
          const state = states[id];
          const undone = state === 'undone';
          return (
            <li key={id} data-memory-saved-entry={entry.key} className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
              <span dir="ltr" className={`break-all rounded bg-surface-overlay px-1 py-0.5 font-mono text-text-primary ${undone ? 'line-through' : ''}`}>{entry.key}</span>
              <span className="shrink-0 text-text-tertiary">
                {t(entry.type === 'rule' ? 'native.memory.rule' : 'native.memory.note')}
                {entry.folderName ? <> · <bdi>{entry.folderName}</bdi></> : null}
              </span>
              <span className={`min-w-0 flex-1 basis-48 break-words ${undone ? 'line-through' : 'text-text-primary'}`}>{entry.summary}</span>
              {undone
                ? <span className="shrink-0 text-text-tertiary">{t('native.memoryNotice.undone')}</span>
                : <button
                    type="button"
                    disabled={state === 'busy'}
                    aria-label={`${t('native.memoryNotice.undo')}: ${entry.key}`}
                    className="shrink-0 text-text-link hover:underline disabled:opacity-50"
                    onClick={() => void undo(entry)}
                  >
                    {t('native.memoryNotice.undo')}
                  </button>}
              {typeof state === 'object' && <span role="alert" className="w-full text-state-error-fg">{state.error}</span>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
