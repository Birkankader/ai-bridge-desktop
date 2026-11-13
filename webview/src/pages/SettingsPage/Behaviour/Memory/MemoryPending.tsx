import { MessageType, type NativeMemoryPending } from '@/shared';
import { useTranslation } from '@/i18n';
import { button, heading, keyChip, quietButton, type RunMemory } from './shared';

interface Props {
  pending: NativeMemoryPending[];
  busy: boolean;
  run: RunMemory;
}

/**
 * Saves the agent asked for while nobody was there to answer their card. Nothing here is in memory until
 * the user approves it; Discard drops it.
 */
export function MemoryPending({ pending, busy, run }: Props) {
  const { t } = useTranslation('settings');
  if (pending.length === 0) return null;
  const resolve = (id: string, approved: boolean) => {
    void run(MessageType.RESOLVE_NATIVE_MEMORY_PENDING, { id, approved });
  };
  return (
    <section data-memory-pending aria-label={t('memory.pendingTitle')} className="mt-5 rounded-xl border border-state-warning-fg/40 bg-surface-overlay p-3">
      <h3 className={heading}>{t('memory.pendingTitle')}</h3>
      <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('memory.pendingDescription')}</p>
      <ul className="m-0 mt-2 list-none divide-y divide-border-subtle p-0">
        {pending.map(item => {
          const where = item.scope === 'project'
            ? t('memory.goesProject', { projects: item.folders.map(folder => folder.name).join(', ') })
            : t('memory.goesEveryChat');
          return (
            <li key={item.id} data-memory-pending-item={item.id} className="py-2.5">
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
                <button
                  type="button"
                  disabled={busy}
                  aria-label={`${t('memory.discard')}: ${item.key}`}
                  onClick={() => resolve(item.id, false)}
                  className={quietButton}
                >
                  {t('memory.discard')}
                </button>
                <button
                  type="button"
                  disabled={busy}
                  aria-label={`${t('memory.approve')}: ${item.key}`}
                  onClick={() => resolve(item.id, true)}
                  className={button}
                >
                  {t('memory.approve')}
                </button>
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
