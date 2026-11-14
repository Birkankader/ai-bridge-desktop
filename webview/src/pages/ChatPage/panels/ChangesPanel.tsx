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

  const picker = (
    <label className="flex items-center gap-2 text-caption text-text-secondary">
      {t('review:views.source')}
      <select
        value={view}
        onChange={(event) => setView(event.target.value as ReviewSessionView)}
        className="h-[26px] rounded-md border border-border-default bg-surface-raised px-1.5 text-label text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        {VIEWS.map((candidate) => <option key={candidate} value={candidate}>{t(`review:views.${candidate}`)}</option>)}
      </select>
    </label>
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
