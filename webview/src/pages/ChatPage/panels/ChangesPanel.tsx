import { lazy, Suspense, useEffect, useState } from 'react';
import type { ReviewSessionView } from '@/components/ReviewSheet/reviewSheetStore';
import { useTranslation } from '@/i18n';
import { useChangesDockRequest } from '../changes/changesDock';
import type { SessionFileChange } from '../changes/sessionChanges';
import { PanelChrome } from './PanelChrome';
import { readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';

/** The review's panes and their diff model come in the first time the tab opens. */
const ChangesReview = lazy(() => import('./ChangesReview'));

const VIEWS: readonly ReviewSessionView[] = ['conversation', 'turns', 'tree'];

/**
 * The Changes tab: what this conversation changed, kept beside the chat while it runs. The files
 * follow the conversation as edits land; a file still waiting for an answer is reviewed here as in
 * the review sheet. Like the sheet it reads the conversation's own record of each edit, by turn,
 * or what `git diff` says of the working tree.
 *
 * The view is kept while the tab is hidden; the panes are not mounted then, so a hidden tab runs
 * no `git`.
 */
export function ChangesPanel({ changes }: { changes: readonly SessionFileChange[] }) {
  const { t } = useTranslation(['chat', 'review']);
  const open = usePanelOpen('changes');
  const [height, setHeight] = useState(() => readPanelHeight('changes'));
  const request = useChangesDockRequest();
  const [view, setView] = useState<ReviewSessionView>(() => request?.view ?? 'conversation');

  // A new request from the changes bar picks its view; the user's own pick stays until the next one.
  useEffect(() => {
    if (request) setView(request.view ?? 'conversation');
  }, [request]);

  // Three short words side by side: one click, and the one on screen is always visible.
  const picker = (
    <div role="radiogroup" aria-label={t('review:views.source')} className="flex rounded-[7px] bg-surface-sunken p-[2px]">
      {VIEWS.map((candidate) => (
        <button
          key={candidate}
          type="button"
          role="radio"
          aria-checked={view === candidate}
          onClick={() => setView(candidate)}
          className={`h-[22px] whitespace-nowrap rounded-[5px] px-[8px] text-label focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${view === candidate ? 'bg-surface-raised font-medium text-text-primary shadow-sm' : 'text-text-secondary hover:text-text-primary'}`}
        >
          {t(`review:views.${candidate}`)}
        </button>
      ))}
    </div>
  );

  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome
        id="changes"
        title={t('changes.title')}
        height={height}
        onHeight={setHeight}
        onClose={() => setPanelOpen('changes', false)}
        footer={picker}
      >
        {open && (
          <Suspense fallback={<p role="status" className="m-0 p-3 text-label text-text-secondary">{t('review:sheet.loading')}</p>}>
            <ChangesReview
              // A request selects its file again, even the one already on screen.
              key={`${view}:${request?.key ?? 0}`}
              changes={changes}
              view={view}
              focusPath={request && (request.view ?? 'conversation') === view ? request.focusPath : undefined}
            />
          </Suspense>
        )}
      </PanelChrome>
    </div>
  );
}
