import { useCallback, useId, useMemo, useRef } from 'react';
import { openSessionChanges, type ReviewSessionView } from '@/components/ReviewSheet/reviewSheetStore';
import { SessionFiles, TurnReview } from '@/components/ReviewSheet/SessionReview';
import { SheetContext, type SheetContextValue } from '@/components/ReviewSheet/SheetParts';
import { useTranslation } from '@/i18n';
import type { SessionFileChange } from '../changes/sessionChanges';
import { setPanelOpen } from './panelState';
import '@/components/ReviewSheet/reviewSheet.css';

/**
 * The review's own views, drawn in the Changes tab: the same panes the review sheet holds, so a
 * file reads, answers and reverts the same way in both. The working tree is not among them: in the
 * tab it is the Git view (`GitPanel`). Loaded the first time the tab opens.
 *
 * The tab has its own close, so the panes draw none; their expand button opens the larger review
 * sheet on the same view and file, and the tab steps aside for it.
 */
export default function ChangesReview({ changes, view, focusPath }: {
  changes: readonly SessionFileChange[];
  view: Exclude<ReviewSessionView, 'tree'>;
  focusPath?: string;
}) {
  const { t } = useTranslation('review');
  const titleId = useId();
  const escapeHandlers = useRef(new Set<() => boolean>());

  const registerEscape = useCallback((handler: () => boolean) => {
    escapeHandlers.current.add(handler);
    return () => {
      escapeHandlers.current.delete(handler);
    };
  }, []);

  const context = useMemo<SheetContextValue>(() => ({
    titleId,
    registerEscape,
    close: () => setPanelOpen('changes', false),
    expanded: false,
    toggleExpanded: (filePath?: string) => {
      setPanelOpen('changes', false);
      openSessionChanges([...changes], filePath, view);
    },
    docked: true,
  }), [titleId, registerEscape, changes, view]);

  return (
    <div
      className="review-dock flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-surface-raised text-text-primary"
      data-changes-review={view}
      onKeyDown={(event) => {
        // Escape closes the smallest thing open in a pane (a note, the explanation box); nothing more.
        if (event.key !== 'Escape') return;
        for (const handler of [...escapeHandlers.current].reverse()) {
          if (handler()) {
            event.preventDefault();
            event.stopPropagation();
            return;
          }
        }
      }}
    >
      <SheetContext.Provider value={context}>
        {view === 'conversation' && <SessionFiles files={changes} focusPath={focusPath} empty={t('views.noChanges')} />}
        {view === 'turns' && <TurnReview />}
      </SheetContext.Provider>
    </div>
  );
}
