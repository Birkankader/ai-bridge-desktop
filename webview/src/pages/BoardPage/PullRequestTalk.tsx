import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ChatBubbleLeftIcon, CheckCircleIcon } from '@heroicons/react/16/solid';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  type BitbucketActivitiesAnswer,
  type BitbucketActivity,
  type BitbucketComment,
  type BitbucketPullRequest,
  type BitbucketUser,
} from '@/shared';
import { anchorLabel } from './DiffView';
import { Avatar, ago } from './ReviewMarks';
import { refOf } from './useReviews';
import { messageOf, type PullRequestRef } from './useWork';

/** The comments a row shows before "show more". */
const SHOWN = 3;

/** One comment or reply on a pull request, as a row of the list shows it. */
export interface Spoken {
  id: number;
  author: string;
  /** Who wrote it, for the avatar's colour: the user name, the display name else. */
  who: string;
  text: string;
  createdDate?: number;
  path?: string;
  line?: number;
  /** An answer to another comment. */
  reply: boolean;
  /** Its thread was resolved on Bitbucket. */
  resolved: boolean;
}

function nameOf(user: BitbucketUser | undefined): string {
  return user?.displayName || user?.name || '';
}

function same(a: BitbucketUser | undefined, b: BitbucketUser | undefined): boolean {
  return Boolean(a?.name && b?.name && a.name.toLowerCase() === b.name.toLowerCase());
}

/**
 * What other people said on a pull request, newest first: every comment and reply of the page of
 * activities, each once, without the ones its author wrote. A reply sits on the place of the
 * comment it answers.
 */
export function spokenByOthers(activities: BitbucketActivity[], author: BitbucketUser | undefined): Spoken[] {
  const out: Spoken[] = [];
  const seen = new Set<number>();
  const walk = (comment: BitbucketComment, reply: boolean, resolved: boolean, path?: string, line?: number) => {
    if (seen.has(comment.id)) return;
    seen.add(comment.id);
    const text = (comment.text ?? '').trim();
    if (text && !same(comment.author, author)) {
      out.push({
        id: comment.id,
        author: nameOf(comment.author),
        who: comment.author?.name || nameOf(comment.author),
        text,
        createdDate: comment.createdDate,
        path,
        line,
        reply,
        resolved,
      });
    }
    for (const answer of comment.comments ?? []) walk(answer, true, resolved, path, line);
  };
  // A reply's own activity is read only when the comment it answers is not on the page.
  for (const replies of [false, true]) {
    for (const activity of activities) {
      if (activity.action !== 'COMMENTED' || !activity.comment) continue;
      if ((activity.commentAction === 'REPLIED') !== replies) continue;
      const comment = activity.comment;
      const resolved = comment.state === 'RESOLVED' || comment.threadResolved === true;
      const anchor = activity.commentAnchor;
      walk(comment, replies, resolved, anchor?.path || undefined, anchor?.path ? anchor.line : undefined);
    }
  }
  return out.sort((a, b) => (b.createdDate ?? 0) - (a.createdDate ?? 0) || b.id - a.id);
}

/**
 * Under a pull request the user opened: what other people said on it, the newest first, read
 * from its activities when it has comments. Each opens the pull request on its activity.
 */
export function PullRequestTalk({ pullRequest, language, onOpen }: {
  pullRequest: BitbucketPullRequest;
  language: string;
  onOpen: (ref: PullRequestRef) => void;
}) {
  const { t } = useTranslation('board');
  const { send, isConnected } = useBridge();
  const [all, setAll] = useState(false);
  const ref = refOf(pullRequest);
  const count = pullRequest.properties?.commentCount ?? 0;
  const query = useQuery({
    // A new comment changes the count, and the row's time: either asks again.
    queryKey: [MessageType.GET_BITBUCKET_PULL_REQUEST_ACTIVITIES, ref?.projectKey, ref?.slug, ref?.id, count, pullRequest.updatedDate],
    enabled: isConnected && ref !== null && count > 0,
    retry: false,
    staleTime: 60_000,
    queryFn: () => send<BitbucketActivitiesAnswer>(MessageType.GET_BITBUCKET_PULL_REQUEST_ACTIVITIES, { ...ref }),
  });
  const spoken = useMemo(
    () => spokenByOthers(query.data?.activities?.values ?? [], pullRequest.author?.user),
    [query.data, pullRequest.author?.user],
  );
  if (!ref || count === 0) return null;
  if (query.isLoading) {
    return (
      <div className="board-pr-talk" aria-busy="true" aria-label={t('talk.loading')}>
        <span className="board-skel h-[9px] w-48 max-w-full" aria-hidden="true" />
      </div>
    );
  }
  if (query.error) {
    return <p className="board-pr-talk text-caption text-text-tertiary" role="status">{t('talk.failed', { error: messageOf(query.error) })}</p>;
  }
  if (spoken.length === 0) return null;
  const open = spoken.filter(each => !each.resolved).length;
  const shown = all ? spoken : spoken.slice(0, SHOWN);
  return (
    <section className="board-pr-talk" aria-label={t('talk.label', { id: pullRequest.id })} data-talk={pullRequest.id}>
      <p className="board-pr-talk__head">
        <ChatBubbleLeftIcon aria-hidden="true" />
        {t('talk.count', { count: spoken.length })}
        {open > 0 && open < spoken.length && <span className="text-text-tertiary"> · {t('talk.open', { count: open })}</span>}
      </p>
      <ul className="board-pr-talk__list">
        {shown.map(each => (
          <li key={each.id}>
            <button
              type="button"
              className="board-pr-talk__item"
              data-comment={each.id}
              data-resolved={each.resolved ? '' : undefined}
              onClick={() => onOpen(ref)}
              title={t('talk.openTitle')}
            >
              <Avatar name={each.who} label={each.author} size={18} />
              <span className="min-w-0 flex-1">
                <span className="board-pr-talk__meta">
                  <span className="font-medium text-text-primary">{each.author}</span>
                  {each.reply && <span>{t('talk.reply')}</span>}
                  {each.path && <span className="font-mono">{anchorLabel({ path: each.path, line: each.line })}</span>}
                  {each.createdDate !== undefined && (
                    <span title={new Date(each.createdDate).toLocaleString(language)}>{ago(each.createdDate, language)}</span>
                  )}
                  {each.resolved && <span className="inline-flex items-center gap-0.5"><CheckCircleIcon aria-hidden="true" />{t('talk.resolved')}</span>}
                </span>
                <span className="board-pr-talk__text">{each.text}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {spoken.length > SHOWN && (
        <button type="button" className="board-findings-link board-pr-talk__more" aria-expanded={all} onClick={() => setAll(previous => !previous)}>
          {all ? t('talk.less') : t('talk.more', { count: spoken.length - SHOWN })}
        </button>
      )}
    </section>
  );
}
