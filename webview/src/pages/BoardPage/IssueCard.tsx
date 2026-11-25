import { useRef, type DragEvent } from 'react';
import { ArrowPathIcon, EllipsisHorizontalIcon, UserIcon } from '@heroicons/react/16/solid';
import { BranchGlyph, IssuePriority, IssueType } from './IssueMarks';
import { Avatar } from './ReviewMarks';
import { useTranslation } from '@/i18n';
import type { JiraIssue, JiraWork } from '@/shared';
import { useBranchPullRequests } from './useWork';

/** The drag data type of a card: the issue key, so only the board's own cards drop here. */
export const ISSUE_DRAG_TYPE = 'application/x-ai-bridge-jira-issue';

/** A pull request's state as one of the board's tones. */
function stateTone(state: string): string {
  return state === 'MERGED' ? 'ready' : state === 'DECLINED' ? 'blocked' : 'info';
}

/**
 * One issue on the board, read from the top: what it is (the type's tile and the key) and whose
 * it is, what it says (the summary), how urgent it is, and docked under it the branch and pull
 * request of work that was started from it. A click opens its detail; it can be dragged to
 * another column, or moved with its menu button from the keyboard.
 */
export function IssueCard({ issue, busy, work, showPullRequest, dragging, onDragging, onOpen, onMove }: {
  issue: JiraIssue;
  busy: boolean;
  /** What the user started from this issue: its branch is shown, and its pull request's state. */
  work?: JiraWork;
  /** Bitbucket is connected, so the branch's pull request can be asked for. */
  showPullRequest?: boolean;
  /** This card is the one in the hand: it is drawn as the slot it left. */
  dragging?: boolean;
  /** The card was picked up (true) or let go of (false). */
  onDragging?: (dragging: boolean) => void;
  onOpen: () => void;
  /** Open the move menu under [anchor]. */
  onMove: (anchor: HTMLElement) => void;
}) {
  const { t } = useTranslation('board');
  const moveButton = useRef<HTMLButtonElement>(null);
  const pickedUp = useRef<number | undefined>(undefined);
  const fields = issue.fields ?? {};
  const assignee = fields.assignee?.displayName ?? fields.assignee?.name ?? null;
  // The newest pull request out of the issue's branch, whatever its state.
  const pullRequests = useBranchPullRequests(work?.workingDir, work?.branch, Boolean(showPullRequest));
  const pullRequest = pullRequests.data?.pullRequests?.values?.[0];

  const onDragStart = (event: DragEvent<HTMLDivElement>) => {
    event.dataTransfer.setData(ISSUE_DRAG_TYPE, issue.key);
    event.dataTransfer.effectAllowed = 'move';
    // A moment later: the picture that follows the pointer is taken of the card as it was.
    if (onDragging) pickedUp.current = window.setTimeout(() => onDragging(true), 0);
  };
  const onDragEnd = () => {
    window.clearTimeout(pickedUp.current);
    onDragging?.(false);
  };

  return (
    <div
      draggable={!busy}
      onDragStart={onDragStart}
      onDragEnd={onDragEnd}
      data-issue-key={issue.key}
      data-issue=""
      data-dragging={dragging ? '' : undefined}
      aria-busy={busy || undefined}
      className="board-card"
    >
      <div className="relative px-2.5 pb-2.5 pt-2">
        <button type="button" onClick={onOpen} className="board-card__open block w-full min-w-0 text-start">
          <span className="flex items-center gap-2 pe-[52px]">
            <IssueType name={fields.issuetype?.name} />
            <span className="board-card__key truncate">{issue.key}</span>
          </span>
          <span className="board-card__summary">{fields.summary ?? issue.key}</span>
        </button>
        <div className="absolute end-2 top-[7px] flex items-center gap-1">
          <button
            ref={moveButton}
            type="button"
            onClick={() => moveButton.current && onMove(moveButton.current)}
            disabled={busy}
            aria-label={t('card.move', { key: issue.key })}
            title={t('card.move', { key: issue.key })}
            aria-haspopup="menu"
            className="app-icon-button board-card__move !h-5 !w-5 !rounded-md"
          >
            <EllipsisHorizontalIcon width={16} height={16} />
          </button>
          {assignee
            ? <Avatar name={assignee} size={20} label={t('card.assignee', { name: assignee })} />
            : (
              <span className="board-nobody" title={t('card.unassigned')}>
                <UserIcon width={11} height={11} aria-hidden="true" />
                <span className="sr-only">{t('card.unassigned')}</span>
              </span>
            )}
        </div>
        {(fields.priority?.name || fields.issuetype?.name || busy) && (
          <div className="mt-2 flex items-center gap-2.5 text-caption leading-4 text-text-tertiary">
            <IssuePriority name={fields.priority?.name} />
            {fields.issuetype?.name && <span className="min-w-0 truncate">{fields.issuetype.name}</span>}
            {busy && (
              <span className="ms-auto inline-flex shrink-0 items-center gap-1 text-text-secondary">
                <ArrowPathIcon width={12} height={12} className="animate-spin" aria-hidden="true" />
                {t('card.moving')}
              </span>
            )}
          </div>
        )}
      </div>
      {work?.branch && (
        <div className="board-card__work flex items-center gap-1.5 px-2.5 py-1.5 text-caption">
          <BranchGlyph className="shrink-0 text-text-tertiary" />
          <span className="board-branch flex-1" title={work.workingDir}><span>{work.branch}</span></span>
          {pullRequest && (
            <span data-pull-request-state={pullRequest.state} data-tone={stateTone(pullRequest.state)} className="board-chip shrink-0">
              {t('card.pullRequest', { id: pullRequest.id, state: t(`pr.state.${pullRequest.state}`, { defaultValue: pullRequest.state }) })}
            </span>
          )}
        </div>
      )}
    </div>
  );
}
