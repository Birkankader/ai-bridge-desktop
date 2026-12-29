import { useCallback, useState } from 'react';
import toast from 'react-hot-toast';
import { useReviewSheet } from '@/components/ReviewSheet';
import { useTranslation } from '@/i18n';
import { cn } from '@/utils/cn';
import { showChangesInDock } from './changesDock';
import type { SessionFileChange } from './sessionChanges';

/** Opens a changed file: a waiting one as its proposal, where it is answered, any other in the Changes tab. */
export function useOpenChangedFile(): (change: SessionFileChange) => void {
  const { openProposal } = useReviewSheet();
  return useCallback((change) => {
    if (change.status === 'pending') {
      // The newest call for the file is the one still waiting.
      const waiting = change.toolUseIds[change.toolUseIds.length - 1];
      if (waiting) openProposal(waiting);
      return;
    }
    showChangesInDock({ focusPath: change.path });
  }, [openProposal]);
}

/** Lines added and removed, read out as a sentence. */
export function ChangeStat({ added, removed }: { added: number; removed: number }) {
  const { t } = useTranslation('chat');
  return (
    <span dir="ltr" role="img" aria-label={t('changes.statLabel', { added, removed })} className="inline-flex shrink-0 gap-[6px] font-mono text-label">
      <span aria-hidden="true" className="text-state-success-fg">{`+${added}`}</span>
      <span aria-hidden="true" className="text-state-error-fg">{`−${removed}`}</span>
    </span>
  );
}

/** Says that older pages of the chat are not counted, with the button that brings them. */
export function PartialChangesNote({ loadOlder, className }: { loadOlder?: () => Promise<void>; className?: string }) {
  const { t } = useTranslation('chat');
  const [loading, setLoading] = useState(false);
  const load = async () => {
    if (!loadOlder || loading) return;
    setLoading(true);
    try {
      await loadOlder();
    } catch (error) {
      toast.error(t('changes.loadOlderFailed', { error: error instanceof Error ? error.message : String(error) }));
    } finally {
      setLoading(false);
    }
  };
  return (
    <div data-changes-partial className={cn('text-text-secondary', className)}>
      <span className="min-w-0 flex-1">{t('changes.partial')}</span>{' '}
      {loadOlder && (
        <button
          type="button"
          onClick={() => void load()}
          disabled={loading}
          className="shrink-0 rounded-md text-text-link hover:bg-surface-hover disabled:text-text-tertiary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {loading ? t('changes.loadingOlder') : t('changes.loadOlder')}
        </button>
      )}
    </div>
  );
}
