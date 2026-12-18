import { useSearchParams } from 'react-router-dom';
import { useAtlassianConnections } from '@/hooks/useAtlassianConnections';
import { useStaticDocumentTitle } from '@/hooks';
import { useTranslation } from '@/i18n';
import { BoardHeader, type BoardTab } from './BoardHeader';
import { IssuesBoard } from './IssuesBoard';
import { PullRequestsTab } from './PullRequestsTab';

/**
 * The Jira and Bitbucket board, a page of the app shell that belongs to no project. Two tabs:
 * **Issues**, the user's Jira issues in columns, and **Pull requests**, their open Bitbucket pull
 * requests to review and the ones they opened.
 */
export function BoardPage() {
  const { t } = useTranslation('board');
  useStaticDocumentTitle(t('title'));
  const [params, setParams] = useSearchParams();
  const tab: BoardTab = params.get('tab') === 'pullRequests' ? 'pullRequests' : 'issues';
  const setTab = (next: BoardTab) => {
    const query = new URLSearchParams(params);
    if (next === 'issues') query.delete('tab');
    else query.set('tab', next);
    setParams(query, { replace: true });
  };
  const bitbucket = useAtlassianConnections().data?.bitbucket;

  return (
    <div className="board-page flex h-full flex-col bg-surface-base">
      <BoardHeader tab={tab} onTab={setTab} />
      <div className="relative flex min-h-0 flex-1 flex-col">
        {tab === 'issues'
          ? <IssuesBoard />
          : <PullRequestsTab connected={Boolean(bitbucket?.url && bitbucket.hasToken)} url={bitbucket?.url ?? null} />}
      </div>
    </div>
  );
}
