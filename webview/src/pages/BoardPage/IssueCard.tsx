import { useRef, type DragEvent } from 'react';
import { EllipsisHorizontalIcon } from '@heroicons/react/24/outline';
import { IssuePriority, IssueType } from './IssueMarks';
import { Avatar } from './ReviewMarks';
import { useTranslation } from '@/i18n';
import type { JiraIssue, JiraWork } from '@/shared';
import { useBranchPullRequests } from './useWork';

/** The drag data type of a card: the issue key, so only the board's own cards drop here. */
export const ISSUE_DRAG_TYPE = 'application/x-ai-bridge-jira-issue';

/**
 * One issue on the board: its key, summary, type, priority and assignee. A click opens its detail;
 * it can be dragged to another column, or moved with its menu button from the keyboard.
 */
export function IssueCard({ issue, busy, work, showPullRequest, onOpen, onMove }: {
  issue: JiraIssue;
  busy: boolean;
  /** What the user started from this issue: its branch is shown, and its pull request's state. */
  work?: JiraWork;
  /** Bitbucket is connected, so the branch's pull request can be asked for. */
  showPullRequest?: boolean;
  onOpen: () => void;
  /** Open the move menu under [anchor]. */
  onMove: (anchor: HTMLElement) => void;
}) {
  const { t } = useTranslation('board');
  const moveButton = useRef<HTMLButtonElement>(null);
  const fields = issue.fields ?? {};
  const assignee = fields.assignee?.displayName ?? fields.assignee?.name ?? null;
  // The newest pull request out of the issue's branch, whatever its state.
  const pullRequests = useBranchPullRequests(work?.workingDir, work?.branch, Boolean(showPullRequest));
  const pullRequest = pullRequests.data?.pullRequests?.values?.[0];

  const onDragStart = (event: DragEvent<HTMLDivElement>) => {
    event.dataTransfer.setData(ISSUE_DRAG_TYPE, issue.key);
    event.dataTransfer.effectAllowed = 'move';
  };

  return (
    <div
      draggable={!busy}
      onDragStart={onDragStart}
      data-issue-key={issue.key}
      data-issue=""
      aria-busy={busy || undefined}
      className={`group cursor-grab border border-border-subtle bg-surface-raised p-2.5 ${busy ? 'opacity-60' : ''}`}
    >
      <div className="flex items-start gap-1">
        <button
          type="button"
          onClick={onOpen}
          className="min-w-0 flex-1 rounded text-start focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
        >
          <span className="flex items-center gap-1.5 font-mono text-[11px] text-text-tertiary">
            <IssueType name={fields.issuetype?.name} />
            {issue.key}
          </span>
          <span className="mt-1 block break-words text-[13.5px] leading-snug text-text-primary">{fields.summary ?? issue.key}</span>
        </button>
        <button
          ref={moveButton}
          type="button"
          onClick={() => moveButton.current && onMove(moveButton.current)}
          disabled={busy}
          aria-label={t('card.move', { key: issue.key })}
          title={t('card.move', { key: issue.key })}
          aria-haspopup="menu"
          className="shrink-0 rounded p-0.5 text-text-tertiary opacity-0 hover:bg-surface-hover hover:text-text-primary focus-visible:opacity-100 group-hover:opacity-100 disabled:opacity-30"
        >
          <EllipsisHorizontalIcon width={16} height={16} />
        </button>
      </div>
      {work?.branch && (
        <div className="mt-2 flex items-center gap-1.5 text-[11px]">
          <span className="board-branch" title={work.workingDir}><span>{work.branch}</span></span>
          {pullRequest && (
            <span data-pull-request-state={pullRequest.state} className={`shrink-0 rounded-full px-2 py-0.5 ${pullRequest.state === 'MERGED' ? 'bg-state-success-bg text-state-success-fg' : pullRequest.state === 'DECLINED' ? 'bg-state-error-bg text-state-error-fg' : 'bg-state-info-bg text-state-info-fg'}`}>
              {t('card.pullRequest', { id: pullRequest.id, state: t(`pr.state.${pullRequest.state}`, { defaultValue: pullRequest.state }) })}
            </span>
          )}
        </div>
      )}
      <div className="mt-2 flex items-center gap-2 text-[11px] text-text-tertiary">
        <IssuePriority name={fields.priority?.name} />
        {fields.issuetype?.name && <span className="min-w-0 truncate">{fields.issuetype.name}</span>}
        <span className="ms-auto flex shrink-0 items-center gap-1.5">
          {busy
            ? t('card.moving')
            : assignee
              ? <Avatar name={assignee} size={20} />
              : t('card.unassigned')}
        </span>
      </div>
    </div>
  );
}
