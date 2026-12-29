import { lazy, Suspense, useEffect, useState } from 'react';
import { openSessionChanges, type ReviewSessionView } from '@/components/ReviewSheet/reviewSheetStore';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useTranslation } from '@/i18n';
import { useLedgerView } from '@/hooks/useLedgerView';
import { PartialChangesNote } from '../changes/changesActions';
import { useChangesDockRequest } from '../changes/changesDock';
import type { SessionFileChange } from '../changes/sessionChanges';
import { ProjectUnavailable } from '../ProjectUnavailable';
import { gitSummaryOf, isRepository } from '../summary/gitSummary';
import { GitPanel } from './GitPanel';
import { PanelChrome } from './PanelChrome';
import { readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';

/** The review's panes and their diff model come in the first time the tab opens. */
const ChangesReview = lazy(() => import('./ChangesReview'));

/** The review's own views, and the history of the project's branch. */
type ChangesView = ReviewSessionView | 'history';

const VIEWS: readonly ChangesView[] = ['conversation', 'turns', 'tree', 'history'];

/**
 * The Changes tab: what this conversation changed, kept beside the chat while it runs, and the
 * project's Git. The files follow the conversation as edits land; a file still waiting for an answer
 * is reviewed here as in the review sheet. Its views are the conversation's own record of each edit,
 * the same by turn, and the project's Git (`GitPanel`): the working tree with commit, push and the
 * pull request, and the branch's history.
 *
 * It opens on the conversation's files, or on Git while the conversation has changed none. The view
 * is kept while the tab is hidden; the review's panes are not mounted then, and the Git view, which
 * keeps a commit message half written, runs no `git`.
 */
export function ChangesPanel({ changes, partial = false, loadOlder, projectUnavailable }: {
  projectUnavailable?: boolean;
  changes: readonly SessionFileChange[];
  /** Older pages of the chat are not loaded, so `changes` may miss some. */
  partial?: boolean;
  loadOlder?: () => Promise<void>;
}) {
  const { t } = useTranslation(['chat', 'review']);
  const ledger = useLedgerView();
  const open = usePanelOpen('changes');
  const [height, setHeight] = useState(() => readPanelHeight('changes'));
  const request = useChangesDockRequest();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  /** What the user or a request chose; null until then. */
  const [picked, setView] = useState<ChangesView | null>(() => (request ? request.view ?? 'conversation' : null));
  const none = changes.length === 0;
  // Chosen as the tab opens, not while it is read: the agent's first edit does not turn the page.
  const start = (): ReviewSessionView => (none && isRepository(gitSummaryOf(workingDir)) ? 'tree' : 'conversation');
  const [first, setFirst] = useState(start);
  useEffect(() => {
    if (open) setFirst(start());
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see above
  }, [open]);
  const view = picked ?? first;
  const onGit = view === 'tree' || view === 'history';
  const [git, setGit] = useState(false);
  useEffect(() => { if (open && onGit) setGit(true); }, [open, onGit]);

  // A new request from the changes bar picks its view; the user's own pick stays until the next one.
  useEffect(() => {
    if (request) setView(request.view ?? 'conversation');
  }, [request]);

  // Four short words side by side: one click, and the one on screen is always visible.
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
          {candidate === 'tree' ? t('git.title') : candidate === 'history' ? t('git.history.title') : t(`review:views.${candidate}`)}
        </button>
      ))}
    </div>
  );

  // The Ledger view heads the tab with how many files the conversation changed and by how much,
  // in large type, and the picker beside it.
  const added = changes.reduce((sum, file) => sum + file.added, 0);
  const removed = changes.reduce((sum, file) => sum + file.removed, 0);
  const footer = ledger ? (
    <div data-ledger-changes-head>
      <div>
        <b>{t('changes.ledgerFiles', { count: changes.length })}</b>
        <span dir="ltr">
          <span data-ledger-add>{`+${added}`}</span> <span data-ledger-del>{`−${removed}`}</span>
        </span>
        <span> {t('changes.ledgerInChat')}</span>
      </div>
      {picker}
    </div>
  ) : picker;

  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome
        id="changes"
        title={t('changes.title')}
        height={height}
        onHeight={setHeight}
        onClose={() => setPanelOpen('changes', false)}
        footer={footer}
      >
        {open && onGit && projectUnavailable && <div className="w-full"><ProjectUnavailable /></div>}
        {git && !projectUnavailable && (
          <GitPanel
            open={open && onGit}
            tab={view === 'history' ? 'history' : 'changes'}
            onExpand={(path) => {
              setPanelOpen('changes', false);
              openSessionChanges([...changes], path, 'tree');
            }}
          />
        )}
        {open && view !== 'tree' && view !== 'history' && (
          <div className="flex min-h-0 min-w-0 flex-1 flex-col">
            {partial && !none && <PartialChangesNote loadOlder={loadOlder} className="shrink-0 border-b border-border-subtle px-3 py-1 text-caption" />}
            <Suspense fallback={<p role="status" className="m-0 p-3 text-label text-text-secondary">{t('review:sheet.loading')}</p>}>
              <ChangesReview
                // A request selects its file again, even the one already on screen.
                key={`${view}:${request?.key ?? 0}`}
                changes={changes}
                view={view}
                focusPath={request && (request.view ?? 'conversation') === view ? request.focusPath : undefined}
              />
            </Suspense>
          </div>
        )}
      </PanelChrome>
    </div>
  );
}
