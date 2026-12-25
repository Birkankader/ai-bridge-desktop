import { MessageType, type NativeMemoryPending } from '@/shared';
import { useTranslation } from '@/i18n';
import { heading, keyChip, type RunMemory } from './shared';
import { Button } from '@/components/Button';

interface Props {
  pending: NativeMemoryPending[];
  busy: boolean;
  run: RunMemory;
  /** The one at this place in the list is answered, and leaves with its buttons. */
  onAnswer: (index: number) => void;
}

/**
 * Saves the agent asked for while nobody was there to answer their card, and notes the app made of a turn
 * that read something from outside the project. Nothing here is in memory until the user approves it;
 * Discard drops it.
 */
export function MemoryPending({ pending, busy, run, onAnswer }: Props) {
  const { t } = useTranslation('settings');
  if (pending.length === 0) return null;
  const resolve = (id: string, approved: boolean) => {
    onAnswer(pending.findIndex(item => item.id === id));
    void run(MessageType.RESOLVE_NATIVE_MEMORY_PENDING, { id, approved });
  };
  return (
    <section data-memory-pending aria-label={t('memory.pendingTitle')} className="rounded-xl border border-state-warning-fg/40 bg-surface-overlay p-3">
      <h3 className={heading}>{t('memory.pendingTitle')}</h3>
      <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('memory.pendingDescription')}</p>
      <ul className="m-0 mt-2 list-none divide-y divide-border-subtle p-0">
        {pending.map(item => {
          const where = item.scope === 'project'
            ? t('memory.goesProject', { projects: item.folders.map(folder => folder.name).join(', ') })
            : t('memory.goesEveryChat');
          return (
            // The next one takes the keyboard itself, not its button: a second Enter must not answer it unread.
            <li key={item.id} data-memory-pending-item={item.id} tabIndex={-1} className="py-2.5 outline-none">
              <div className="flex flex-wrap items-center gap-2">
                <span dir="ltr" className={keyChip}>{item.key}</span>
                <span className="text-xs text-text-secondary">{where}</span>
                <span className="text-xs text-text-tertiary">{t(item.type === 'rule' ? 'memory.rule' : 'memory.note')}</span>
              </div>
              {item.tool === 'delete_memory'
                ? <p className="m-0 mt-1 text-sm text-state-warning-fg">{t('memory.pendingRemoves')}</p>
                : <p className="m-0 mt-1 break-words text-sm leading-relaxed text-text-primary">{item.text}</p>}
              {item.before && <p className="m-0 mt-1 break-words text-xs text-text-tertiary line-through">{item.before}</p>}
              <div className="mt-2 flex justify-end gap-2">
                <Button variant="quiet"
                  disabled={busy}
                  aria-label={`${t('memory.discard')}: ${item.key}`}
                  onClick={() => resolve(item.id, false)}
                >
                  {t('memory.discard')}
                </Button>
                <Button variant="line"
                  disabled={busy}
                  aria-label={`${t('memory.approve')}: ${item.key}`}
                  onClick={() => resolve(item.id, true)}
                >
                  {t('memory.approve')}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
